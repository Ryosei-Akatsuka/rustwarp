//! `components/alerts/` + `lib/alerts/index.jsx` の再現。
//! 標準/拡張アラートを画面上部（メニューバーの下）に積み、期限切れを自動消去する。
//! インラインアラート（`AlertType::Inline`）は `menu_bar` 側で描画する。

use std::time::Duration;

use egui::{Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{Alert, AlertIcon, AlertLevel, AlertType, AppState, Command};
use rw_theme::{
    Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame::{self, Palette};

#[derive(Clone, Debug)]
enum AlertButtonKind {
    SaveNow,
    Download,
    Reconnect(String),
    Custom(Option<Command>),
}

struct ButtonSpec {
    label: String,
    kind: AlertButtonKind,
}

/// アラート 1 件の翻訳済みメッセージ（`lib/alerts/index.jsx`）。
pub fn localized_message(alert: &Alert) -> String {
    if alert.alert_type == AlertType::Extension {
        let ext_name = match alert.extension_id.as_deref() {
            Some("microbit") => "micro:bit",
            Some("ev3") => "LEGO MINDSTORMS EV3",
            Some("boost") => "LEGO BOOST",
            Some("wedo2") => "LEGO Education WeDo 2.0",
            Some("gdxfor") => "Go Direct Force & Acceleration",
            Some(other) => other,
            None => return alert.message.clone(),
        };
        return rw_i18n::t_args(
            "tw.alerts.lostPeripheralConnection",
            "Lost connection to {extensionName}.",
            &[("extensionName", ext_name)],
        );
    }
    match alert.alert_id.as_deref() {
        Some("createSuccess") => {
            rw_i18n::t("gui.alerts.createsuccess", "New project created.")
        }
        Some("createCopySuccess") => {
            rw_i18n::t("gui.alerts.createcopysuccess", "Project saved as a copy.")
        }
        Some("createRemixSuccess") => {
            rw_i18n::t("gui.alerts.createremixsuccess", "Project saved as a remix.")
        }
        Some("creating") => rw_i18n::t("gui.alerts.creating", "Creating new…"),
        Some("creatingCopy") => rw_i18n::t("gui.alerts.creatingCopy", "Copying project…"),
        Some("creatingRemix") => rw_i18n::t("gui.alerts.creatingRemix", "Remixing project…"),
        Some("creatingError") => rw_i18n::t(
            "gui.alerts.creatingError",
            "Could not create the project. Please try again!",
        ),
        Some("savingError") => rw_i18n::t("gui.alerts.savingError", "Project could not save."),
        Some("saveSuccess") => rw_i18n::t("gui.alerts.savesuccess", "Project saved."),
        Some("twSaveToDiskSuccess") => {
            rw_i18n::t("tw.alerts.savedToDisk", "Saved to your computer.")
        }
        Some("saving") => rw_i18n::t("gui.alerts.saving", "Saving project…"),
        Some("twCreatingRestorePoint") => {
            rw_i18n::t("tw.alerts.creatingRestorePoint", "Creating restore point…")
        }
        Some("twRestorePointSuccess") => rw_i18n::t(
            "tw.alerts.restorePointSuccess",
            "Access restore points in \"File\"",
        ),
        Some("twRestorePointError") => rw_i18n::t(
            "tw.alerts.restorePointError",
            "Could not create restore point",
        ),
        Some("cloudInfo") => rw_i18n::t_args(
            "gui.alerts.cloudInfo",
            "Please note, cloud variables only support numbers, not letters or symbols. {learnMoreLink}",
            &[("learnMoreLink", "")],
        )
        .trim_end()
        .to_owned(),
        Some("importingAsset") => rw_i18n::t("gui.alerts.importing", "Importing…"),
        _ => alert.message.clone(),
    }
}

fn localized_link_label(alert: &Alert) -> Option<String> {
    if alert.alert_id.as_deref() == Some("cloudInfo") {
        Some(rw_i18n::t("gui.alerts.cloudInfoLearnMore", "Learn more."))
    } else {
        alert.link_label.clone()
    }
}

fn buttons_for(alert: &Alert) -> Vec<ButtonSpec> {
    let mut buttons = Vec::new();
    if alert.show_save_now {
        buttons.push(ButtonSpec {
            label: rw_i18n::t("gui.alerts.tryAgain", "Try Again"),
            kind: AlertButtonKind::SaveNow,
        });
    }
    if alert.show_download {
        buttons.push(ButtonSpec {
            label: rw_i18n::t("gui.alerts.download", "Download"),
            kind: AlertButtonKind::Download,
        });
    }
    if alert.show_reconnect {
        buttons.push(ButtonSpec {
            label: rw_i18n::t("gui.connection.reconnect", "Reconnect"),
            kind: AlertButtonKind::Reconnect(alert.extension_id.clone().unwrap_or_default()),
        });
    }
    if let Some(action) = &alert.action {
        buttons.push(ButtonSpec {
            label: action.label.clone(),
            kind: AlertButtonKind::Custom(action.command.clone()),
        });
    }
    buttons
}

// scratch-gui components/alerts/alert.css:74-98 (.alert-connection-button)
const ACTION_BUTTON_MIN_WIDTH: f32 = 104.0; // alert.css:76 (width: 6.5rem = 104px)
const ACTION_BUTTON_MIN_HEIGHT: f32 = 32.0; // alert.css:75 (min-height: 2rem = 32px)
const ACTION_BUTTON_PAD_X: f32 = 14.4; // alert.css:77 (padding: 0.55rem 0.9rem -> 0.9rem = 14.4px)
const ACTION_BUTTON_PAD_Y: f32 = 8.8; // alert.css:77 (0.55rem = 8.8px)
const ACTION_BUTTON_GAP: f32 = 13.0; // alert.css:93,97 (margin-right/left: 13px)
const ACTION_BUTTON_RADIUS: u8 = 6; // alert.css:78 (border-radius: 0.35rem = 5.6px ≈ 6px)
const ACTION_BUTTON_STYLE: TextStyle = TextStyle::gui(12.32).bold(); // alert.css:81-82 (font-weight: 700; font-size: 0.77rem = 12.32px)
const ALERT_TOP_OFFSET: f32 = 53.0; // scratch-gui components/gui/gui.css:315 (margin-top: 53px)
const ALERT_MAX_WIDTH: f32 = 548.0; // scratch-gui components/alerts/alerts.css:3 (max-width: 548px)
const ALERT_MARGIN_BOTTOM: f32 = 7.0; // scratch-gui components/alerts/alert.css:16 (margin-bottom: 7px)
const ALERT_RADIUS: u8 = 8; // scratch-gui components/alerts/alert.css:11 (border-radius: $space = 8px)
const ALERT_MSG_FONT_SIZE: f32 = 13.0; // scratch-gui components/alerts/alert.css:51 (font-size: .8125rem = 13px)
const ALERT_MSG_LINE_HEIGHT: f32 = 14.0; // scratch-gui components/alerts/alert.css:52 (line-height: .875rem = 14px)
const ALERT_MSG_COLOR: Color32 = Color32::from_rgb(0x55, 0x55, 0x55); // scratch-gui components/alerts/alert.css:49 (color: #555)
const ALERT_WARN_BG: Color32 = Color32::from_rgb(0xFF, 0xF0, 0xDF); // scratch-gui components/alerts/alert.css:22 (#FFF0DF)
const ALERT_WARN_BORDER: Color32 = Color32::from_rgb(0xFF, 0x8C, 0x1A); // scratch-gui components/alerts/alert.css:23,79 (#FF8C1A)
const CLOSE_CONTAINER_SIZE: f32 = 30.0; // scratch-gui components/alerts/alert.css:69-70 (30px x 30px)
const CLOSE_CIRCLE_RADIUS: f32 = 14.0; // scratch-gui components/close-button/close-button.css:36-37 (1.75rem = 28px -> r = 14px)
const CLOSE_RING_WIDTH: f32 = 2.0; // scratch-gui components/close-button/close-button.css:38,43 (box-shadow: 0 0 0 2px)

// scratch-gui components/alerts/alert.css:24 (rgba(255, 140, 26, 0.25))
fn alert_warn_shadow() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 140, 26, 64)
}

// scratch-gui components/close-button/close-button.css:42-43 (hsla(29, 100%, 54%, 0.2) = rgba(255, 134, 20, 0.2))
fn close_orange_bg() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 134, 20, 51)
}

struct LaidOutButton {
    width: f32,
    height: f32,
    layout: text::TextLayout,
}

fn alert_close_request_id() -> egui::Id {
    egui::Id::unique("rw-alert-vim-close")
}

/// Dismiss the alert under the Vim focus ring (`Esc`). The request is applied by the next draw so
/// alert indices stay valid for the whole frame. Takes the state explicitly because `vim_input`
/// already owns it (egui storage is empty during dispatch).
pub(crate) fn close_focused(ctx: &egui::Context, vim: &rw_vim::VimState) -> bool {
    let Some(node) = vim.focus.active() else {
        return false;
    };
    if node.id.scope() != rw_vim::Scope::Modal {
        return false;
    }
    let rw_vim::FocusId::Item { key, .. } = &node.id else {
        return false;
    };
    let Some(rest) = key.strip_prefix("alert:") else {
        return false;
    };
    let Some(index) = rest
        .split(':')
        .next()
        .and_then(|value| value.parse::<usize>().ok())
    else {
        return false;
    };
    ctx.data_mut(|data| data.insert_temp(alert_close_request_id(), index));
    ctx.request_repaint();
    true
}

fn take_close_request(ctx: &egui::Context) -> Option<usize> {
    ctx.data_mut(|data| {
        let index = data.get_temp::<usize>(alert_close_request_id());
        data.remove::<usize>(alert_close_request_id());
        index
    })
}

fn icon_slot_width(alert: &Alert) -> f32 {
    match alert.icon {
        Some(AlertIcon::Spinner) => 42.0,
        Some(AlertIcon::Success) | Some(AlertIcon::Extension(_)) => 36.0,
        None => 0.0,
    }
}

fn measure_button_width(ctx: &egui::Context, label: &str) -> f32 {
    let text_w = text::measure(ctx, label, ACTION_BUTTON_STYLE).x;
    (text_w + ACTION_BUTTON_PAD_X * 2.0)
        .ceil()
        .max(ACTION_BUTTON_MIN_WIDTH)
}

fn buttons_total_width(widths: &[f32], has_close: bool) -> f32 {
    let mut w = 0.0;
    let count = widths.len();
    for (i, &btn_w) in widths.iter().enumerate() {
        w += btn_w;
        if i + 1 < count || has_close {
            w += ACTION_BUTTON_GAP;
        }
    }
    if has_close {
        w += 30.0;
    }
    w
}

fn layout_buttons(
    ctx: &egui::Context,
    buttons: &[ButtonSpec],
    has_close: bool,
    card_width: f32,
    icon_w: f32,
) -> Vec<LaidOutButton> {
    if buttons.is_empty() {
        return Vec::new();
    }
    let desired: Vec<f32> = buttons
        .iter()
        .map(|spec| measure_button_width(ctx, &spec.label))
        .collect();
    let count = buttons.len();
    let close_w = if has_close { 30.0 } else { 0.0 };
    let gaps_count = count.saturating_sub(1) + usize::from(has_close);
    let gaps_w = gaps_count as f32 * ACTION_BUTTON_GAP;
    let min_msg_w = 80.0_f32.min((card_width - 34.0 - icon_w).max(40.0));
    let max_btns_w = (card_width - 34.0 - icon_w - close_w - gaps_w - 8.0 - min_msg_w)
        .max(40.0 * count as f32);
    let total_desired: f32 = desired.iter().sum();
    let scale = if total_desired > max_btns_w && total_desired > 0.0 {
        max_btns_w / total_desired
    } else {
        1.0
    };

    buttons
        .iter()
        .zip(desired)
        .map(|(spec, w)| {
            let width = if scale < 1.0 {
                (w * scale).floor().max(40.0)
            } else {
                w
            };
            let wrap_w = (width - ACTION_BUTTON_PAD_X * 2.0).max(16.0);
            let layout = text::layout(
                ctx,
                &spec.label,
                ACTION_BUTTON_STYLE,
                Overflow::Wrap(wrap_w),
            );
            let height = if layout.lines.len() <= 1 {
                ACTION_BUTTON_MIN_HEIGHT
            } else {
                (layout.size.y + ACTION_BUTTON_PAD_Y * 2.0)
                    .ceil()
                    .max(ACTION_BUTTON_MIN_HEIGHT)
            };
            LaidOutButton {
                width,
                height,
                layout,
            }
        })
        .collect()
}

fn clamped_alerts_x(screen: Rect, width: f32, rtl: bool) -> f32 {
    let center_x = screen.center().x + if rtl { -17.0 } else { 17.0 };
    let max_x = (screen.right() - width).max(screen.left());
    (center_x - width / 2.0).clamp(screen.left(), max_x)
}

/// アラートを描く。モーダルより先に呼ぶこと。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let now = ctx.input(|i| i.time);
    if let Some(wait) = state.modals.tick_alerts(now) {
        ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.05)));
    }

    let popup_indices: Vec<usize> = state
        .modals
        .alerts
        .iter()
        .enumerate()
        .filter(|(_, a)| a.alert_type != AlertType::Inline)
        .map(|(i, _)| i)
        .collect();
    if popup_indices.is_empty() {
        return;
    }

    let rtl = rw_i18n::is_rtl();
    let pal = frame::palette(theme);
    let screen = ctx.content_rect();

    let width = popup_indices
        .iter()
        .map(|&idx| {
            let alert = &state.modals.alerts[idx];
            let msg = localized_message(alert);
            let link = localized_link_label(alert);
            let full_msg = match &link {
                Some(l) => format!("{msg} {l}"),
                None => msg,
            };
            let msg_w = text::measure(ctx, &full_msg, TextStyle::gui(ALERT_MSG_FONT_SIZE).bold()).x;
            let icon_w = icon_slot_width(alert);
            let btns = buttons_for(alert);
            let btn_widths: Vec<f32> = btns
                .iter()
                .map(|b| measure_button_width(ctx, &b.label))
                .collect();
            let trailing_w = buttons_total_width(&btn_widths, alert.close_button);
            (msg_w + icon_w + trailing_w + 76.0).clamp(234.0, ALERT_MAX_WIDTH)
        })
        .fold(234.0, f32::max)
        .min(screen.width());
    let pos = pos2(clamped_alerts_x(screen, width, rtl), ALERT_TOP_OFFSET);

    let mut close_index: Option<usize> = None;
    let mut triggered_button: Option<(usize, AlertButtonKind)> = None;
    let mut open_url: Option<String> = None;

    egui::Area::new(egui::Id::unique("alerts-bar"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for &index in &popup_indices {
                let alert = &state.modals.alerts[index];
                let msg = localized_message(alert);
                let link_label = localized_link_label(alert);
                let buttons = buttons_for(alert);
                let icon_w = icon_slot_width(alert);
                let laid_out_buttons =
                    layout_buttons(ui.ctx(), &buttons, alert.close_button, width, icon_w);
                let height = alert_height(
                    ui,
                    width,
                    alert,
                    &msg,
                    link_label.as_deref(),
                    &laid_out_buttons,
                );
                let (rect, _) =
                    ui.allocate_exact_size(vec2(width, height + ALERT_MARGIN_BOTTOM), Sense::hover());
                let card = Rect::from_min_size(rect.min, vec2(width, height));
                alert_card(
                    ui,
                    card,
                    alert,
                    &msg,
                    link_label.as_deref(),
                    &buttons,
                    &laid_out_buttons,
                    index,
                    rtl,
                    &pal,
                    &mut close_index,
                    &mut triggered_button,
                    &mut open_url,
                );
            }
        });

    if let Some(url) = open_url {
        rt.send(Command::Raw {
            method: "openURL".into(),
            args_json: serde_json::json!([url]).to_string(),
        });
    }
    if let Some(triggered) = triggered_button {
        let (index, kind) = triggered;
        match kind {
            AlertButtonKind::SaveNow => {
                state.modals.show_standard_alert("saving");
                rt.send(Command::SaveProject);
            }
            AlertButtonKind::Download => {
                rt.send(Command::SaveProject);
            }
            AlertButtonKind::Reconnect(ext_id) => {
                if !ext_id.is_empty() {
                    super::connection::open_for_extension(state, rt, &ext_id);
                }
                close_index = Some(index);
            }
            AlertButtonKind::Custom(cmd) => {
                if let Some(command) = cmd {
                    rt.send(command);
                }
            }
        }
    }
    if close_index.is_none() {
        close_index = take_close_request(ctx);
    }
    if let Some(index) = close_index
        && index < state.modals.alerts.len()
    {
        state.modals.alerts.remove(index);
    }
}

fn alert_height(
    ui: &egui::Ui,
    width: f32,
    alert: &Alert,
    msg: &str,
    link_label: Option<&str>,
    buttons: &[LaidOutButton],
) -> f32 {
    let icon_w = icon_slot_width(alert);
    let btn_widths: Vec<f32> = buttons.iter().map(|b| b.width).collect();
    let trailing_w = buttons_total_width(&btn_widths, alert.close_button);
    let text_width = (width - 34.0 - icon_w - trailing_w - 8.0).max(60.0);
    let full = match link_label {
        Some(l) => format!("{msg} {l}"),
        None => msg.to_owned(),
    };
    let galley = text::layout(
        ui.ctx(),
        &full,
        TextStyle::gui(ALERT_MSG_FONT_SIZE)
            .bold()
            .line_height(ALERT_MSG_LINE_HEIGHT),
        Overflow::Wrap(text_width),
    );
    let max_btn_h = buttons.iter().map(|b| b.height).fold(0.0f32, f32::max);
    let min_h = if !buttons.is_empty() {
        (max_btn_h + 30.0).max(62.59375)
    } else {
        54.0
    };
    (galley.size.y + 30.0).max(min_h)
}

#[allow(clippy::too_many_arguments)]
fn alert_card(
    ui: &mut egui::Ui,
    rect: Rect,
    alert: &Alert,
    msg: &str,
    link_label: Option<&str>,
    buttons: &[ButtonSpec],
    laid_out_buttons: &[LaidOutButton],
    index: usize,
    rtl: bool,
    pal: &Palette,
    close_index: &mut Option<usize>,
    triggered_button: &mut Option<(usize, AlertButtonKind)>,
    open_url: &mut Option<String>,
) {
    let (bg, border, shadow) = match alert.level {
        AlertLevel::Warn => (ALERT_WARN_BG, ALERT_WARN_BORDER, alert_warn_shadow()),
        AlertLevel::Success => (
            pal.extensions_light,    // scratch-gui components/alerts/alert.css:28
            pal.extensions_tertiary, // scratch-gui components/alerts/alert.css:29
            pal.extensions_light,    // scratch-gui components/alerts/alert.css:30
        ),
        AlertLevel::Info => (pal.ui_white, pal.ui_tertiary, pal.ui_tertiary),
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(ALERT_RADIUS),
        Stroke::new(2.0, shadow), // scratch-gui components/alerts/alert.css:24,30 (box-shadow: 0 0 0 2px)
        StrokeKind::Outside,
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(ALERT_RADIUS), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(ALERT_RADIUS),
        Stroke::new(1.0, border), // scratch-gui components/alerts/alert.css:23,29 (border: 1px solid)
        StrokeKind::Inside,
    );

    let icon_w = icon_slot_width(alert);
    if let Some(icon) = alert.icon {
        let icon_rect = if rtl {
            Rect::from_min_size(
                pos2(rect.right() - 17.0 - 24.0, rect.center().y - 12.0),
                vec2(24.0, 24.0),
            )
        } else {
            Rect::from_min_size(
                pos2(rect.left() + 17.0, rect.center().y - 12.0),
                vec2(24.0, 24.0),
            )
        };
        match icon {
            AlertIcon::Spinner => {
                super::paint_spinner(
                    ui.painter(),
                    icon_rect.center() + vec2(1.0, 0.0),
                    26.0,
                    pal.extensions_light,
                    pal.extensions_tertiary,
                );
            }
            AlertIcon::Success => {
                frame::image_fit(
                    ui,
                    icon_rect,
                    rw_theme::gui_asset!("lib/assets/icon--success.svg"),
                );
            }
            AlertIcon::Extension(ext) => {
                if let Some(asset) = extension_alert_icon(ext) {
                    frame::image_fit(ui, icon_rect, asset);
                }
            }
        }
    }

    let btn_widths: Vec<f32> = laid_out_buttons.iter().map(|b| b.width).collect();
    let trailing_w = buttons_total_width(&btn_widths, alert.close_button);
    let (msg_left, msg_right) = if rtl {
        (
            rect.left() + 17.0 + trailing_w + if trailing_w > 0.0 { 8.0 } else { 0.0 },
            rect.right() - 17.0 - icon_w,
        )
    } else {
        (
            rect.left() + 17.0 + icon_w,
            rect.right() - 17.0 - trailing_w - if trailing_w > 0.0 { 8.0 } else { 0.0 },
        )
    };
    let msg_w = (msg_right - msg_left).max(40.0);
    let msg_style = TextStyle::gui(ALERT_MSG_FONT_SIZE)
        .bold()
        .line_height(ALERT_MSG_LINE_HEIGHT);
    let msg_color = if alert.level == AlertLevel::Info {
        pal.text_primary
    } else {
        ALERT_MSG_COLOR
    };

    let actual_msg_w = if let (Some(label), Some(url)) = (link_label, alert.link_url.as_deref()) {
        let combined = format!("{msg} {label}");
        let galley = text::layout(ui.ctx(), &combined, msg_style, Overflow::Wrap(msg_w));
        let top_y = rect.center().y - galley.size.y / 2.0;
        let x = if rtl { msg_right - galley.size.x } else { msg_left };
        galley.paint(ui.painter(), pos2(x, top_y), msg_color);
        let link_w = text::measure(ui.ctx(), label, msg_style).x;
        let link_rect = Rect::from_min_size(
            pos2(
                if rtl {
                    x
                } else {
                    x + (galley.size.x - link_w).max(0.0)
                },
                top_y + galley.size.y - 14.0,
            ),
            vec2(link_w, 15.0),
        );
        ui.painter().line_segment(
            [
                pos2(link_rect.left(), link_rect.bottom() - 1.0),
                pos2(link_rect.right(), link_rect.bottom() - 1.0),
            ],
            Stroke::new(1.0, msg_color),
        );
        let link_resp = ui
            .interact(
                link_rect,
                ui.scope_id().with(("alert-link", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let link_focus = crate::vim::id(rw_vim::Scope::Modal, format!("alert:{index}:link"));
        if crate::vim::registering(ui.ctx()) {
            crate::vim::register(
                ui.ctx(),
                rw_vim::FocusNode::new(
                    link_focus.clone(),
                    link_rect,
                    rw_vim::FocusKind::Button,
                    label.to_owned(),
                    3,
                ),
            );
        }
        if link_resp.clicked() || crate::vim::activate(ui.ctx(), &link_focus) {
            *open_url = Some(url.to_owned());
        }
        galley.size.x
    } else {
        let galley = text::layout(ui.ctx(), msg, msg_style, Overflow::Wrap(msg_w));
        let x = if rtl { msg_right - galley.size.x } else { msg_left };
        galley.paint(
            ui.painter(),
            pos2(x, rect.center().y - galley.size.y / 2.0),
            msg_color,
        );
        galley.size.x
    };

    // `.alert { justify-content: flex-start }` + `.alert-message { padding-right: 0.5rem }`
    // Buttons follow the message directly rather than being flush to the far edge.
    let mut cursor = if rtl {
        (msg_right - actual_msg_w - 8.0).min(rect.right() - 16.0)
    } else {
        (msg_left + actual_msg_w + 8.0).max(rect.left() + 16.0)
    };

    for (btn_idx, (spec, laid_out)) in buttons.iter().zip(laid_out_buttons).enumerate() {
        let btn_w = laid_out.width;
        let btn_h = laid_out.height;
        let btn_rect = if rtl {
            let r = Rect::from_min_size(
                pos2(cursor - btn_w, rect.center().y - btn_h / 2.0),
                vec2(btn_w, btn_h),
            );
            cursor -= btn_w + ACTION_BUTTON_GAP;
            r
        } else {
            let r = Rect::from_min_size(
                pos2(cursor, rect.center().y - btn_h / 2.0),
                vec2(btn_w, btn_h),
            );
            cursor += btn_w + ACTION_BUTTON_GAP;
            r
        };
        let resp = ui
            .interact(
                btn_rect,
                ui.scope_id().with(("alert-action", index, btn_idx)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let action_focus = crate::vim::id(
            rw_vim::Scope::Modal,
            format!("alert:{index}:action:{btn_idx}"),
        );
        if crate::vim::registering(ui.ctx()) {
            crate::vim::register(
                ui.ctx(),
                rw_vim::FocusNode::new(
                    action_focus.clone(),
                    btn_rect,
                    rw_vim::FocusKind::Button,
                    spec.label.clone(),
                    btn_idx + 1,
                ),
            );
        }
        ui.painter().rect_filled(
            btn_rect,
            CornerRadius::same(ACTION_BUTTON_RADIUS),
            ALERT_WARN_BORDER,
        );
        let mut line_y = btn_rect.center().y - laid_out.layout.size.y / 2.0;
        for line in &laid_out.layout.lines {
            let line_x = btn_rect.center().x - line.width / 2.0;
            text::paint_baseline(
                ui.painter(),
                pos2(line_x, line_y + line.baseline),
                &line.text,
                ACTION_BUTTON_STYLE,
                Color32::WHITE,
            );
            line_y += line.height;
        }
        if resp.clicked() || crate::vim::activate(ui.ctx(), &action_focus) {
            *triggered_button = Some((index, spec.kind.clone()));
        }
    }

    if alert.close_button {
        let half_container = CLOSE_CONTAINER_SIZE * 0.5;
        let btn_center_x = if rtl {
            cursor - half_container
        } else {
            cursor + half_container
        };
        let button = Rect::from_center_size(
            pos2(btn_center_x, rect.center().y),
            vec2(CLOSE_CONTAINER_SIZE, CLOSE_CONTAINER_SIZE),
        );
        let resp = ui
            .interact(
                button,
                ui.scope_id().with(("alert-close", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let close_focus = crate::vim::id(rw_vim::Scope::Modal, format!("alert:{index}:close"));
        if crate::vim::registering(ui.ctx()) {
            crate::vim::register(
                ui.ctx(),
                rw_vim::FocusNode::new(
                    close_focus.clone(),
                    button,
                    rw_vim::FocusKind::Button,
                    "Close",
                    0,
                ),
            );
        }
        let color = match alert.level {
            AlertLevel::Warn => close_orange_bg(),
            AlertLevel::Success => pal.extensions_transparent,
            AlertLevel::Info => pal.ui_black_transparent,
        };
        // scratch-gui components/close-button/close-button.css:35-44 (1.75rem = 28px circle + 2px box-shadow)
        let ring = if resp.hovered() { 4.0 } else { CLOSE_RING_WIDTH };
        ui.painter()
            .circle_filled(button.center(), CLOSE_CIRCLE_RADIUS, color);
        ui.painter().circle_stroke(
            button.center(),
            CLOSE_CIRCLE_RADIUS + ring * 0.5,
            Stroke::new(ring, color),
        );
        // scratch-gui components/close-button/close-button.css:64-65 (0.75rem = 12px)
        let icon_rect = Rect::from_center_size(button.center(), vec2(12.0, 12.0));
        let close_icon = match alert.level {
            AlertLevel::Warn => {
                rw_theme::gui_asset!("components/close-button/icon--close-orange.svg")
            }
            AlertLevel::Success | AlertLevel::Info => {
                rw_theme::gui_asset!("components/close-button/icon--close.svg")
            }
        };
        // `icon--close.svg` is a `+` rotated 45 deg into `×` per `close-button.css`.
        egui::Image::new(close_icon)
            .rotate(std::f32::consts::FRAC_PI_4, vec2(0.5, 0.5))
            .paint_at(ui, icon_rect);
        if resp.clicked() || crate::vim::activate(ui.ctx(), &close_focus) {
            *close_index = Some(index);
        }
    }
}

fn extension_alert_icon(ext: &str) -> Option<egui::ImageSource<'static>> {
    match ext {
        "microbit" => Some(rw_theme::gui_asset!(
            "lib/libraries/extensions/microbit/microbit-small.svg"
        )),
        "ev3" => Some(rw_theme::gui_asset!(
            "lib/libraries/extensions/ev3/ev3-small.svg"
        )),
        "boost" => Some(rw_theme::gui_asset!(
            "lib/libraries/extensions/boost/boost-small.svg"
        )),
        "wedo2" => Some(rw_theme::gui_asset!(
            "lib/libraries/extensions/wedo2/wedo-small.svg"
        )),
        "gdxfor" => Some(rw_theme::gui_asset!(
            "lib/libraries/extensions/gdxfor/gdxfor-small.svg"
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_position_clamps_within_narrow_viewport_ltr_and_rtl() {
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(482.0, 412.0));
        for rtl in [false, true] {
            for width in [482.0, 460.0, 300.0] {
                let x = clamped_alerts_x(narrow, width, rtl);
                assert!(
                    x >= narrow.left() && x + width <= narrow.right() + 0.01,
                    "rtl={rtl} width={width} produced x={x} outside {narrow:?}"
                );
            }
        }

        // Canonical 1280x720 preserves the +/-17px visual offset.
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        assert_eq!(clamped_alerts_x(wide, 400.0, false), 640.0 + 17.0 - 200.0);
        assert_eq!(clamped_alerts_x(wide, 400.0, true), 640.0 - 17.0 - 200.0);
    }

    #[test]
    fn action_buttons_size_dynamically_for_localized_labels_and_wrap_on_narrow_cards() {
        let ctx = egui::Context::default();
        Theme::default().install(&ctx);
        ctx.run_ui(Default::default(), |ui| {
            let en = vec![
                ButtonSpec {
                    label: "Try Again".into(),
                    kind: AlertButtonKind::SaveNow,
                },
                ButtonSpec {
                    label: "Download".into(),
                    kind: AlertButtonKind::Download,
                },
            ];
            let laid_en = layout_buttons(ui.ctx(), &en, true, 548.0, 36.0);
            assert_eq!(laid_en[0].width, ACTION_BUTTON_MIN_WIDTH);
            assert_eq!(laid_en[0].height, ACTION_BUTTON_MIN_HEIGHT);
            assert_eq!(laid_en[1].width, ACTION_BUTTON_MIN_WIDTH);
            assert_eq!(laid_en[1].height, ACTION_BUTTON_MIN_HEIGHT);

            let ru = vec![ButtonSpec {
                label: "Повторить попытку".into(),
                kind: AlertButtonKind::SaveNow,
            }];
            let laid_ru = layout_buttons(ui.ctx(), &ru, true, 548.0, 36.0);
            assert!(
                laid_ru[0].width > ACTION_BUTTON_MIN_WIDTH,
                "Russian label should expand past 104px, got {}",
                laid_ru[0].width
            );

            // Two long Russian buttons on a 482px card should fit within card width without overflowing.
            let ru_pair = vec![
                ButtonSpec {
                    label: "Повторить попытку".into(),
                    kind: AlertButtonKind::SaveNow,
                },
                ButtonSpec {
                    label: "Переподключиться".into(),
                    kind: AlertButtonKind::Download,
                },
            ];
            let laid_narrow = layout_buttons(ui.ctx(), &ru_pair, true, 482.0, 36.0);
            let widths: Vec<f32> = laid_narrow.iter().map(|b| b.width).collect();
            let trailing = buttons_total_width(&widths, true);
            assert!(
                34.0 + 36.0 + 8.0 + trailing + 60.0 <= 482.01,
                "buttons trailing width {trailing} overflows 482px card"
            );
        })
        .drop_without_applying_deltas();
    }
}
