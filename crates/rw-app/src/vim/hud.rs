//! App-owned Vim HUD.
//!
//! `rw-vim` owns the focus ring, which-key panel, help overlay and the default bottom-left mode
//! badge. The default badge sits on top of the Backpack bar in the editor layout, so the app
//! hides that one (only while drawing) and paints the same information as a compact badge at the
//! top-right of the tab panel, where no interactive chrome lives.
//!
//! This module is also the single place that reconciles the two textual channels surfaces use:
//! `VimState::status` (persistent pane/tool state) and `VimState::message` (transient command
//! feedback). A status set by one pane must never survive a scope change, and a message that
//! repeats the status is shown once.

use egui::{CornerRadius, FontId, Id, LayerId, Order, Pos2, Rect, vec2};
use rw_theme::Theme;
use rw_vim::{CommandEvent, Mode, Scope, VimState};

const ANCHOR_ID: &str = "rw-app-vim-hud-anchor";
const STATUS_OWNER_ID: &str = "rw-app-vim-status-owner";
const MAX_CHARS: usize = 80;

/// The editor tab panel recorded by the layout for this frame.
pub fn set_anchor(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(ANCHOR_ID), rect));
}

/// Draw the Vim overlays, replacing the core's Backpack-covering mode badge.
///
/// When Vim is off this is exactly `rw_vim::show`, so the disabled layer stays pixel-neutral.
pub fn show(ctx: &egui::Context, theme: &Theme) -> Vec<CommandEvent> {
    if !rw_vim::with_state(ctx, |vim| vim.enabled) {
        return rw_vim::show(ctx, theme);
    }

    // The core badge is painted at `content.left()+8, content.bottom()-18`, over the Backpack
    // strip. Hide it for this draw only; the setting is restored immediately afterwards.
    let (hud, status_line) =
        rw_vim::with_state(ctx, |vim| (vim.settings.hud, vim.settings.status_line));
    if status_line {
        rw_vim::with_state(ctx, |vim| vim.settings.status_line = false);
    }
    rw_vim::with_state(ctx, reconcile);

    let events = rw_vim::show(ctx, theme);

    if status_line {
        rw_vim::with_state(ctx, |vim| {
            vim.settings.status_line = true;
            if hud {
                draw_badge(ctx, vim, theme, super::pane_prefix_pending(ctx));
            }
        });
    }
    // Remember which scope produced the status so the next frame can drop it if the scope has
    // changed without the surface replacing the text.
    rw_vim::with_state(ctx, |vim| remember_status(ctx, vim));
    events
}

/// Clear the status left behind by a pane the user has left.
///
/// A surface refreshes `status` while it draws. If the scope changed since the previous frame and
/// the text is still byte-identical, nothing in the new scope wrote it: it is stale. A new status
/// written by the new pane during draw is kept.
pub fn clear_stale_status(ctx: &egui::Context, vim: &mut VimState) {
    let owner = ctx.data(|data| data.get_temp::<(Scope, String)>(Id::unique(STATUS_OWNER_ID)));
    if let Some((scope, status)) = owner
        && scope != vim.scope
        && vim.status == status
    {
        vim.status.clear();
        vim.clear_pending();
    }
}

fn remember_status(ctx: &egui::Context, vim: &VimState) {
    ctx.data_mut(|data| {
        data.insert_temp(Id::unique(STATUS_OWNER_ID), (vim.scope, vim.status.clone()));
    });
}

/// Merge `status` and `message` into one line and drop completed-motion noise.
pub fn reconcile(vim: &mut VimState) {
    if is_completed_motion(&vim.status) {
        vim.status.clear();
    }
    if let Some(message) = &vim.message {
        let text = message.text.trim();
        if text.is_empty() || (!vim.status.is_empty() && text == vim.status.trim()) {
            vim.message = None;
        }
    }
}

/// The detail half of the badge: status plus a genuinely different message.
pub fn detail_text(vim: &VimState) -> String {
    let status = vim.status.trim();
    let message = vim
        .message
        .as_ref()
        .map(|message| message.text.trim())
        .unwrap_or_default();
    if status.is_empty() {
        return message.to_owned();
    }
    if message.is_empty() || status == message {
        return status.to_owned();
    }
    format!("{status}  {message}")
}

/// The complete badge label. Public so the HUD rules stay unit-tested without a GPU.
pub fn badge_text(vim: &VimState) -> String {
    badge_text_with_pane(vim, false)
}

/// [`badge_text`] with the app-owned pane prefix. The prefix is shown instead of the surface
/// parser's `pending`, which the block adapter rewrites from its own state every frame.
pub fn badge_text_with_pane(vim: &VimState, pane_pending: bool) -> String {
    let mut head = format!(" {}", vim.mode.label());
    if vim.scope != Scope::Editor {
        head.push(' ');
        head.push_str(vim.scope.label());
    }
    if let Some(count) = vim.count {
        head.push(' ');
        head.push_str(&count.to_string());
    }
    let pending = if pane_pending {
        Some("Ctrl+w")
    } else {
        visible_pending(&vim.pending)
    };
    if let Some(pending) = pending {
        head.push(' ');
        head.push_str(pending);
    }
    let detail = detail_text(vim);
    if detail.is_empty() {
        head
    } else {
        truncate(format!("{head}  {detail}"), MAX_CHARS)
    }
}

/// A completed motion is not a pending key sequence.
fn is_completed_motion(text: &str) -> bool {
    matches!(text.trim(), "h" | "j" | "k" | "l")
}

fn visible_pending(pending: &str) -> Option<&str> {
    let pending = pending.trim();
    if pending.is_empty()
        || pending.chars().all(|ch| ch.is_ascii_digit())
        || is_completed_motion(pending)
    {
        None
    } else {
        Some(pending)
    }
}

fn truncate(mut text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    text = text.chars().take(max.saturating_sub(1)).collect();
    text.push('…');
    text
}

fn draw_badge(ctx: &egui::Context, vim: &VimState, theme: &Theme, pane_pending: bool) {
    let text = badge_text_with_pane(vim, pane_pending);
    let font = FontId::monospace(12.0);
    let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text, font, theme.ui_white));
    let anchor = ctx
        .data(|data| data.get_temp::<Rect>(Id::unique(ANCHOR_ID)))
        .filter(Rect::is_positive)
        .unwrap_or_else(|| ctx.content_rect());
    let badge_size = galley.size() + vec2(12.0, 6.0);
    let pos = Pos2::new(
        (anchor.right() - 8.0 - galley.size().x).max(anchor.left() + 8.0),
        (anchor.center().y - badge_size.y * 0.5).max(anchor.top()),
    );
    let rect = Rect::from_min_size(pos, badge_size);
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("rw-vim-badge")));
    let color = match vim.mode {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_and_message_with_the_same_text_is_shown_once() {
        let mut vim = VimState {
            scope: Scope::Workspace,
            status: "made variable".into(),
            ..Default::default()
        };
        vim.set_message("made variable");
        reconcile(&mut vim);
        assert_eq!(vim.status, "made variable");
        assert!(vim.message.is_none());
        assert_eq!(detail_text(&vim), "made variable");
        assert_eq!(badge_text(&vim), " NORMAL workspace  made variable");
    }

    #[test]
    fn a_distinct_message_stays_after_the_status() {
        let mut vim = VimState {
            status: "paint: Brush 481,361".into(),
            ..Default::default()
        };
        vim.set_message("saved");
        reconcile(&mut vim);
        assert_eq!(detail_text(&vim), "paint: Brush 481,361  saved");
    }

    #[test]
    fn completed_motions_are_not_pending_or_status_text() {
        for motion in ["h", "j", "k", "l"] {
            let mut vim = VimState {
                status: motion.into(),
                pending: motion.into(),
                ..Default::default()
            };
            reconcile(&mut vim);
            assert!(vim.status.is_empty(), "{motion}");
            assert_eq!(visible_pending(&vim.pending), None, "{motion}");
            assert_eq!(badge_text(&vim), " NORMAL");
        }
    }

    #[test]
    fn the_app_pane_prefix_is_shown_instead_of_a_surface_pending_key() {
        let vim = VimState {
            // What `BlockVim::sync` leaves in the shared field after a leader was eaten by the
            // block parser in the old design.
            pending: "m".into(),
            ..Default::default()
        };
        assert_eq!(badge_text(&vim), " NORMAL m");
        assert_eq!(badge_text_with_pane(&vim, true), " NORMAL Ctrl+w");
    }

    #[test]
    fn a_real_prefix_stays_visible() {
        let mut vim = VimState {
            pending: "Ctrl+w".into(),
            ..Default::default()
        };
        assert_eq!(visible_pending(&vim.pending), Some("Ctrl+w"));
        vim.pending = "d".into();
        assert_eq!(visible_pending(&vim.pending), Some("d"));
        vim.pending = "3".into();
        assert_eq!(visible_pending(&vim.pending), None);
    }

    #[test]
    fn stale_status_is_dropped_after_a_scope_change() {
        let ctx = egui::Context::default();
        let mut vim = VimState {
            scope: Scope::Paint,
            status: "paint: Brush 481,361".into(),
            ..Default::default()
        };
        remember_status(&ctx, &vim);
        vim.scope = Scope::Sound;
        clear_stale_status(&ctx, &mut vim);
        assert!(vim.status.is_empty());
    }

    #[test]
    fn a_fresh_status_from_the_new_scope_survives() {
        let ctx = egui::Context::default();
        let mut vim = VimState {
            scope: Scope::Paint,
            status: "paint: Brush 481,361".into(),
            ..Default::default()
        };
        remember_status(&ctx, &vim);
        vim.scope = Scope::Sound;
        vim.status = "sound: pop 0.42s".into();
        clear_stale_status(&ctx, &mut vim);
        assert_eq!(vim.status, "sound: pop 0.42s");
    }
}
