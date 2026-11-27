//! `components/alerts/` + `lib/alerts/index.jsx` の再現。
//! 標準/拡張アラートを画面上部（メニューバーの下）に積み、期限切れを自動消去する。
//! インラインアラート（`AlertType::Inline`）は `menu_bar` 側で描画する。

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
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

fn icon_slot_width(alert: &Alert) -> f32 {
    match alert.icon {
        Some(AlertIcon::Spinner) => 42.0,
        Some(AlertIcon::Success) | Some(AlertIcon::Extension(_)) => 36.0,
        None => 0.0,
    }
}

fn buttons_total_width(buttons: &[ButtonSpec], has_close: bool) -> f32 {
    let mut w = 0.0;
    let count = buttons.len();
    for i in 0..count {
        w += 104.0;
        if i + 1 < count || has_close {
            w += 13.0;
        }
    }
    if has_close {
        w += 30.0;
    }
    w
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
    let center_x = screen.center().x + if rtl { -17.0 } else { 17.0 };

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
            let msg_w = text::measure(ctx, &full_msg, TextStyle::gui(13.0).bold()).x;
            let icon_w = icon_slot_width(alert);
            let btns = buttons_for(alert);
            let trailing_w = buttons_total_width(&btns, alert.close_button);
            (msg_w + icon_w + trailing_w + 76.0).clamp(234.0, 548.0)
        })
        .fold(234.0, f32::max)
        .min(screen.width());
    let pos = pos2(center_x - width / 2.0, 53.0);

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
                let height = alert_height(ui, width, alert, &msg, link_label.as_deref(), &buttons);
                let (rect, _) = ui.allocate_exact_size(vec2(width, height + 7.0), Sense::hover());
                let card = Rect::from_min_size(rect.min, vec2(width, height));
                alert_card(
                    ui,
                    card,
                    alert,
                    &msg,
                    link_label.as_deref(),
                    &buttons,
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
    if let Some((index, kind)) = triggered_button {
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
                    rt.send(Command::Raw {
                        method: "extensionManager.loadExtensionURL".into(),
                        args_json: serde_json::json!([ext_id]).to_string(),
                    });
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
    buttons: &[ButtonSpec],
) -> f32 {
    let icon_w = icon_slot_width(alert);
    let trailing_w = buttons_total_width(buttons, alert.close_button);
    let text_width = (width - 34.0 - icon_w - trailing_w - 8.0).max(60.0);
    let full = match link_label {
        Some(l) => format!("{msg} {l}"),
        None => msg.to_owned(),
    };
    let galley = text::layout(
        ui.ctx(),
        &full,
        TextStyle::gui(13.0).bold().line_height(14.0),
        Overflow::Wrap(text_width),
    );
    (galley.size.y + 30.0).max(if !buttons.is_empty() { 62.59375 } else { 54.0 })
}

#[allow(clippy::too_many_arguments)]
fn alert_card(
    ui: &mut egui::Ui,
    rect: Rect,
    alert: &Alert,
    msg: &str,
    link_label: Option<&str>,
    buttons: &[ButtonSpec],
    index: usize,
    rtl: bool,
    pal: &Palette,
    close_index: &mut Option<usize>,
    triggered_button: &mut Option<(usize, AlertButtonKind)>,
    open_url: &mut Option<String>,
) {
    let (bg, border, shadow) = match alert.level {
        AlertLevel::Warn => (
            Color32::from_rgb(0xFF, 0xF0, 0xDF),
            Color32::from_rgb(0xFF, 0x8C, 0x1A),
            Color32::from_rgba_unmultiplied(255, 140, 26, 64),
        ),
        AlertLevel::Success => (
            pal.extensions_light,
            pal.extensions_tertiary,
            pal.extensions_light,
        ),
        AlertLevel::Info => (pal.ui_white, pal.ui_tertiary, pal.ui_tertiary),
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(2.0, shadow),
        StrokeKind::Outside,
    );
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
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

    let trailing_w = buttons_total_width(buttons, alert.close_button);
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
    let msg_style = TextStyle::gui(13.0).bold().line_height(14.0);
    let msg_color = Color32::from_rgb(0x55, 0x55, 0x55);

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
        if link_resp.clicked() {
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

    for (btn_idx, spec) in buttons.iter().enumerate() {
        let btn_rect = if rtl {
            let r = Rect::from_min_size(pos2(cursor - 104.0, rect.center().y - 16.0), vec2(104.0, 32.0));
            cursor -= 104.0 + 13.0;
            r
        } else {
            let r = Rect::from_min_size(pos2(cursor, rect.center().y - 16.0), vec2(104.0, 32.0));
            cursor += 104.0 + 13.0;
            r
        };
        let resp = ui
            .interact(
                btn_rect,
                ui.scope_id().with(("alert-action", index, btn_idx)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            btn_rect,
            CornerRadius::same(6),
            Color32::from_rgb(0xFF, 0x8C, 0x1A),
        );
        text::paint_aligned(
            ui.painter(),
            btn_rect.center(),
            Align2::CENTER_CENTER,
            &spec.label,
            TextStyle::gui(12.32).bold(),
            Color32::WHITE,
        );
        if resp.clicked() {
            *triggered_button = Some((index, spec.kind.clone()));
        }
    }

    if alert.close_button {
        let btn_center_x = if rtl { cursor - 15.0 } else { cursor + 15.0 };
        let button = Rect::from_center_size(pos2(btn_center_x, rect.center().y), vec2(30.0, 30.0));
        let resp = ui
            .interact(
                button,
                ui.scope_id().with(("alert-close", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let color = match alert.level {
            AlertLevel::Warn => Color32::from_rgba_unmultiplied(255, 140, 26, 51),
            AlertLevel::Success => Color32::from_rgba_unmultiplied(15, 189, 140, 51),
            AlertLevel::Info => pal.ui_black_transparent,
        };
        ui.painter().circle_filled(button.center(), 15.0, color);
        let icon_rect = Rect::from_center_size(button.center(), vec2(12.0, 12.0));
        let close_icon = match alert.level {
            AlertLevel::Warn => {
                rw_theme::gui_asset!("components/close-button/icon--close-orange.svg")
            }
            AlertLevel::Success | AlertLevel::Info => {
                rw_theme::gui_asset!("components/close-button/icon--close.svg")
            }
        };
        frame::image_fit(ui, icon_rect, close_icon);
        if resp.clicked() {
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
