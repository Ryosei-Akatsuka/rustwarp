//! Mode badge, focus ring, which-key hints and the keyboard pointer.

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, vec2,
};
use rw_theme::Theme;

use crate::command::{self, CommandEvent};
use crate::focus::FocusKind;
use crate::state::{Mode, VimState};

pub struct HelpRow {
    pub keys: &'static str,
    pub description: &'static str,
}

/// The static part of `:help`. Surface adapters append their own rows through
/// [`crate::state::VimState::status`] and the per-domain help tables.
pub const HELP_ROWS: &[HelpRow] = &[
    HelpRow {
        keys: "h / l",
        description: "previous / next argument or field",
    },
    HelpRow {
        keys: "j / k",
        description: "next / previous block (pre-order)",
    },
    HelpRow {
        keys: "w / b",
        description: "next / previous stack head",
    },
    HelpRow {
        keys: "0 / $",
        description: "first / last block of the stack",
    },
    HelpRow {
        keys: "gg / G",
        description: "first / last stack",
    },
    HelpRow {
        keys: "{n}gg",
        description: "nth stack",
    },
    HelpRow {
        keys: "x / dd",
        description: "delete block / stack",
    },
    HelpRow {
        keys: "D",
        description: "delete to end of stack",
    },
    HelpRow {
        keys: "yy / Y",
        description: "yank block / stack",
    },
    HelpRow {
        keys: "d{motion} y{motion} c{motion}",
        description: "operators",
    },
    HelpRow {
        keys: "diw daw dib dab",
        description: "text objects",
    },
    HelpRow {
        keys: "p / P",
        description: "paste below / above",
    },
    HelpRow {
        keys: "u / Ctrl+r",
        description: "undo / redo",
    },
    HelpRow {
        keys: ".",
        description: "repeat last change",
    },
    HelpRow {
        keys: "v / V",
        description: "visual / visual-line",
    },
    HelpRow {
        keys: "i a o O",
        description: "insert block before / after / below / above",
    },
    HelpRow {
        keys: "I / A",
        description: "edit first / last argument",
    },
    HelpRow {
        keys: "Enter",
        description: "edit first field",
    },
    HelpRow {
        keys: "gd",
        description: "go to custom block definition",
    },
    HelpRow {
        keys: "Ctrl+o / Ctrl+i",
        description: "jump back / forward",
    },
    HelpRow {
        keys: "m{a-z} / '{a-z}",
        description: "set / jump to mark",
    },
    HelpRow {
        keys: "q{a-z} / @{a-z}",
        description: "record / replay macro",
    },
    HelpRow {
        keys: "/ ? n N * #",
        description: "search",
    },
    HelpRow {
        keys: "zz / zt / zb",
        description: "center / top / bottom",
    },
    HelpRow {
        keys: "+ / -",
        description: "zoom in / out",
    },
    HelpRow {
        keys: "gt / gT",
        description: "next / previous tab",
    },
    HelpRow {
        keys: "Ctrl+w h/j/k/l  (or \\ h/j/k/l)",
        description: "focus the pane left / below / above / right",
    },
    HelpRow {
        keys: "Ctrl+w w  (or \\ w)",
        description: "cycle editor panes",
    },
    HelpRow {
        keys: "Ctrl+w m/s/a/c/p/o  (or \\ ...)",
        description: "menu / sprites / assets / code / paint / sound",
    },
    HelpRow {
        keys: ":",
        description: "command line",
    },
    HelpRow {
        keys: ":help",
        description: "this overlay",
    },
    HelpRow {
        keys: ":set vim / novim",
        description: "enable / disable Vim",
    },
    HelpRow {
        keys: "Ctrl+Alt+V",
        description: "toggle Vim from any surface",
    },
    HelpRow {
        keys: "Esc",
        description: "normal mode / close overlay",
    },
];

pub fn help_rows() -> &'static [HelpRow] {
    HELP_ROWS
}

/// Draw all Vim-owned overlays and return command-line events for the host to dispatch.
pub fn show(ctx: &egui::Context, state: &mut VimState, theme: &Theme) -> Vec<CommandEvent> {
    let mut events = Vec::new();
    if !state.enabled {
        return events;
    }

    if let Some(event) = command::show(ctx, state, theme) {
        events.push(event);
    }

    let now = ctx.input(|input| input.time);
    if state
        .message
        .as_ref()
        .is_some_and(|message| !message.visible(now))
    {
        state.message = None;
    }

    draw_focus_ring(ctx, state, theme);
    draw_mode_badge(ctx, state, theme);
    draw_pointer(ctx, state, theme);
    command::show_help(ctx, state, theme);

    if state.settings.which_key && !state.pending.is_empty() {
        draw_which_key(ctx, state, theme);
    }

    events
}

fn draw_focus_ring(ctx: &egui::Context, state: &VimState, theme: &Theme) {
    let Some(node) = state.focus.active() else {
        return;
    };
    // Text edits draw their own caret/selection; block/paint/sound canvases draw their own
    // cursors, so a generic rectangle would only add visual noise.
    if matches!(
        node.kind,
        FocusKind::Text | FocusKind::Block | FocusKind::Field | FocusKind::Canvas
    ) {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("rw-vim-ring")));
    let color = match state.mode {
        Mode::Visual | Mode::VisualLine | Mode::VisualBlock => theme.red_primary,
        Mode::Pointer => theme.looks_secondary,
        _ => theme.motion_primary,
    };
    let rect = node.rect.expand(2.0);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(2.0, color),
        StrokeKind::Outside,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.top() - 16.0), vec2(18.0, 14.0)),
        CornerRadius::same(3),
        color,
    );
}

fn draw_mode_badge(ctx: &egui::Context, state: &VimState, theme: &Theme) {
    if !state.settings.status_line {
        return;
    }
    let mut text = format!(" {} ", state.mode.label());
    if state.scope != crate::state::Scope::Editor {
        text.push_str(state.scope.label());
        text.push(' ');
    }
    if let Some(count) = state.count {
        text.push_str(&count.to_string());
    }
    if !state.pending.is_empty() {
        text.push(' ');
        text.push_str(&state.pending);
    }
    if !state.status.is_empty() {
        text.push_str("  ");
        text.push_str(&state.status);
    }
    if let Some(message) = &state.message {
        text.push_str("  ");
        text.push_str(&message.text);
    }

    let font = FontId::monospace(12.0);
    let galley =
        ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.clone(), font.clone(), theme.ui_white));
    let content = ctx.content_rect();
    let pos = Pos2::new(
        content.left() + 8.0,
        content.bottom() - galley.size().y - 18.0,
    );
    let rect = Rect::from_min_size(pos, galley.size() + vec2(12.0, 6.0));
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("rw-vim-badge")));
    let color = match state.mode {
        Mode::Insert => theme.motion_primary,
        Mode::Visual | Mode::VisualLine | Mode::VisualBlock => theme.red_primary,
        Mode::Command | Mode::Search => theme.looks_secondary,
        Mode::Pointer => theme.data_primary,
        Mode::StageInput => theme.sound_primary,
        _ => theme.text_primary,
    };
    painter.rect_filled(rect, CornerRadius::same(4), color);
    painter.galley(pos + vec2(6.0, 3.0), galley, theme.ui_white);
}

fn draw_which_key(ctx: &egui::Context, state: &VimState, theme: &Theme) {
    let dynamic = state
        .which_key_rows
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let rows = if !dynamic.is_empty() {
        &dynamic[..]
    } else {
        match state.pending.as_str() {
            "d" => &[
                "w  word",
                "b  stack",
                "d  line",
                "i  inner object",
                "a  around object",
            ][..],
            "y" => &[
                "w  word",
                "b  stack",
                "y  line",
                "i  inner object",
                "a  around object",
            ][..],
            "c" => &[
                "w  word",
                "b  stack",
                "c  line",
                "i  inner object",
                "a  around object",
            ][..],
            "g" => &[
                "g  first stack",
                "d  definition",
                "t  next tab",
                "T  previous tab",
            ][..],
            "Ctrl+w" => &[
                "h/j/k/l  pane left/below/above/right",
                "w  cycle panes",
                "m/t/s/a/c/p/o/b  pane by name",
            ][..],
            "z" => &["z  center", "t  top", "b  bottom"][..],
            "m" => &["a-z  set mark"][..],
            "'" => &["a-z  jump to mark"][..],
            "q" => &["a-z  record macro"][..],
            "@" => &["a-z  replay macro", "@  repeat macro"][..],
            _ => &[][..],
        }
    };
    if rows.is_empty() {
        return;
    }
    let font = FontId::monospace(12.0);
    let content = ctx.content_rect();
    let width = 220.0;
    let height = rows.len() as f32 * 18.0 + 12.0;
    let pos = Pos2::new(content.left() + 8.0, content.bottom() - 36.0 - height);
    let rect = Rect::from_min_size(pos, vec2(width, height));
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("rw-vim-which")));
    painter.rect_filled(rect, CornerRadius::same(4), theme.ui_modal_background);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    for (index, row) in rows.iter().enumerate() {
        painter.text(
            pos + vec2(8.0, 6.0 + index as f32 * 18.0),
            Align2::LEFT_TOP,
            *row,
            font.clone(),
            theme.text_primary,
        );
    }
}

fn draw_pointer(ctx: &egui::Context, state: &VimState, theme: &Theme) {
    if !state.pointer.visible {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("rw-vim-pointer")));
    let pos = state.pointer.pos;
    let color = if state.pointer.down {
        theme.red_primary
    } else {
        theme.ui_white
    };
    let shadow = Color32::from_black_alpha(180);
    for delta in [vec2(1.0, 1.0), vec2(0.0, 0.0)] {
        let p = pos + delta;
        painter.line_segment(
            [p - vec2(10.0, 0.0), p + vec2(10.0, 0.0)],
            Stroke::new(1.5, if delta.x > 0.0 { shadow } else { color }),
        );
        painter.line_segment(
            [p - vec2(0.0, 10.0), p + vec2(0.0, 10.0)],
            Stroke::new(1.5, if delta.x > 0.0 { shadow } else { color }),
        );
    }
    painter.circle_stroke(pos, 4.0, Stroke::new(1.5, color));
}
