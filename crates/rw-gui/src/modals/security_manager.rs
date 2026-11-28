//! `components/tw-security-manager-modal/` implementation (GPL-3.0).

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, SecurityPromptKind};
use rw_theme::{
    Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame::{self, Palette};

const WIDTH: f32 = 500.0;
const BUTTON_DELAY_SECS: f64 = 0.75;

const DEFINITELY_EXECUTABLE: &[&str] = &[
    "exe", "msi", "msix", "msixbundle", "com", "scf", "scr", "sct", "dll", "appx", "appxbundle",
    "reg", "iso", "drv", "sys", "app", "dmg", "pkg", "so", "a", "run", "appimage", "deb", "rpm",
    "snap", "flatpakref", "jar", "crx", "xpi", "url", "webloc", "inetloc", "lnk", "shortcut",
    "bat", "cmd", "ps1", "psm1", "asp", "vbs", "vbe", "ws", "wsf", "wsc", "ahk", "docm", "dotm",
    "xlm", "xlsm", "xltm", "xla", "xlam", "pptm", "potm", "ppsm", "sldm", "sh", "js", "jse",
    "wsh", "py", "apk", "hta", "dylib",
];

fn is_definitely_executable(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    DEFINITELY_EXECUTABLE.contains(&lower.as_str())
}

pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let Some(prompt_id) = state.modals.security_manager.as_ref().map(|s| s.id) else {
        state.modals.close();
        return;
    };

    let now = ctx.input(|i| i.time);
    let enabled = {
        let sm = state.modals.security_manager.as_mut().expect("security_manager");
        let opened_at = *sm.opened_at.get_or_insert(now);
        let elapsed = (now - opened_at).max(0.0);
        if elapsed < BUTTON_DELAY_SECS {
            ctx.request_repaint_after(Duration::from_secs_f64((BUTTON_DELAY_SECS - elapsed).max(0.02)));
            false
        } else {
            true
        }
    };

    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t("tw.securityManager.title", "Extension Security"))
        .width(WIDTH)
        .top(100.0)
        .close_on_escape(enabled);

    let mut decision: Option<(bool, bool)> = None;
    {
        let sm = state.modals.security_manager.as_mut().expect("security_manager");
        let frame_res = frame::modal(ctx, theme, "security-manager-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + 36.0, body.top() + 24.0),
                vec2((body.width() - 72.0).max(120.0), body.height() - 24.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());
                let mut y = content.top();

                match sm.kind {
                    SecurityPromptKind::LoadExtension => {
                        let is_data = sm.url.starts_with("data:");
                        let heading = if is_data {
                            rw_i18n::t(
                                "tw.loadExtension.embedded",
                                "The project wants to load a custom extension with the code:",
                            )
                        } else {
                            rw_i18n::t(
                                "tw.loadExtension.url",
                                "The project wants to load a custom extension from the URL:",
                            )
                        };
                        y += paragraph(ui, content, y, &heading, &pal);
                        y += url_box(ui, content, y, &sm.url, &pal);

                        if sm.can_change_unsandboxed {
                            let check = Rect::from_min_size(pos2(content.left(), y + 2.0), vec2(18.0, 18.0));
                            let label = rw_i18n::t("tw.loadExtension.unsandboxed", "Run without sandbox");
                            let label_w = text::measure(ui.ctx(), &label, TextStyle::gui(15.0)).x;
                            let hit = Rect::from_min_size(
                                pos2(check.left(), y),
                                vec2((18.0 + 8.0 + label_w).min(content.width()), 24.0),
                            );
                            let hit_resp = ui
                                .interact(hit, ui.scope_id().with("sm-unsandboxed-row"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let chk = frame::checkbox(ui, check, sm.unsandboxed, &pal, "sm-unsandboxed");
                            if hit_resp.clicked() || chk {
                                sm.unsandboxed = !sm.unsandboxed;
                            }
                            text::paint_aligned(
                                ui.painter(),
                                pos2(check.right() + 8.0, check.center().y),
                                Align2::LEFT_CENTER,
                                &label,
                                TextStyle::gui(15.0),
                                pal.text_primary,
                            );
                            y += 32.0;
                            if sm.unsandboxed {
                                let warn = rw_i18n::t_args(
                                    "tw.loadExtension.unsandboxedWarning",
                                    "Loading extensions without the sandbox is dangerous. It will be able to corrupt your project, delete your settings, phish for passwords, and other bad things. The {APP_NAME} developers are not responsible for any resulting issues.",
                                    &[],
                                );
                                y += danger_box(ui, content, y, &warn, &pal);
                            }
                        }
                        if !sm.unsandboxed {
                            let info = rw_i18n::t(
                                "tw.loadExtension.sandboxed",
                                "While the code will be sandboxed, it will still have access to information about your device such as your IP and general location. Make sure you trust the author of this extension before continuing.",
                            );
                            y += paragraph(ui, content, y, &info, &pal);
                        }
                    }
                    SecurityPromptKind::Fetch => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t("tw.fetch.title", "The project wants to connect to the website:"),
                            &pal,
                        );
                        y += url_box(ui, content, y, &sm.url, &pal);
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.securityManager.why",
                                "This could be used to download images or sounds, implement multiplayer, access an API, or for malicious purposes. This will share your IP address, general location, and possibly other data with the website.",
                            ),
                            &pal,
                        );
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.securityManager.trust",
                                "If allowed, further requests to the same website will be automatically allowed.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::OpenWindow => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t("tw.openWindow.title", "The project wants to open a new window or tab with the URL:"),
                            &pal,
                        );
                        y += url_box(ui, content, y, &sm.url, &pal);
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.openWindow.dangerous",
                                "This website has not been reviewed by the {APP_NAME} developers. It may contain dangerous or malicious content.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::Redirect => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t("tw.redirect.title", "The project wants to navigate this tab to the URL:"),
                            &pal,
                        );
                        y += url_box(ui, content, y, &sm.url, &pal);
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.redirect.dangerous",
                                "This website has not been reviewed by the {APP_NAME} developers. It may contain dangerous or malicious content.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::Download => {
                        let msg = rw_i18n::t_args(
                            "tw.download.file",
                            "The project wants to download a file to your computer. It will be saved as {name} in your downloads folder.",
                            &[("name", &sm.name)],
                        );
                        y += paragraph(ui, content, y, &msg, &pal);
                        if !sm.url.is_empty() {
                            y += url_box(ui, content, y, &sm.url, &pal);
                        }
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.download.danger",
                                "This file has not been reviewed by the {APP_NAME} developers.",
                            ),
                            &pal,
                        );
                        if is_definitely_executable(&sm.name) {
                            let exec_warn = rw_i18n::t(
                                "tw.download.executable",
                                "This is an executable file format that may contain malicious code if you run it.",
                            );
                            y += danger_box(ui, content, y, &exec_warn, &pal);
                        }
                    }
                    SecurityPromptKind::RecordAudio => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.recordAudio.title",
                                "The project wants to record audio from your microphone.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::RecordVideo => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.recordVideo.title",
                                "The project wants to record video from your camera.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::ReadClipboard => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.readClipboard.title",
                                "The project wants to read your clipboard.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::Notify => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.notify.title",
                                "The project wants to display notifications.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::Geolocate => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.geolocate.title",
                                "The project wants to know your precise location.",
                            ),
                            &pal,
                        );
                    }
                    SecurityPromptKind::Embed => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t("tw.embed.title", "The project wants to embed a frame with the URL:"),
                            &pal,
                        );
                        y += url_box(ui, content, y, &sm.url, &pal);
                    }
                }

                // Deny & Allow buttons
                let deny_label = rw_i18n::t("tw.securityManager.deny", "Deny");
                let allow_label = rw_i18n::t("tw.securityManager.allow", "Allow");
                let btn_style = TextStyle::gui(14.0).bold();
                let deny_w = (text::measure(ui.ctx(), &deny_label, btn_style).x + 36.0).max(88.0);
                let allow_w = (text::measure(ui.ctx(), &allow_label, btn_style).x + 36.0).max(88.0);
                let btn_h = 40.0;
                let btn_y = y + 4.0;
                let rtl = rw_i18n::is_rtl();
                let (deny_rect, allow_rect) = if rtl {
                    let allow = Rect::from_min_size(pos2(content.left(), btn_y), vec2(allow_w, btn_h));
                    let deny = Rect::from_min_size(pos2(allow.right() + 8.0, btn_y), vec2(deny_w, btn_h));
                    (deny, allow)
                } else {
                    let allow = Rect::from_min_size(pos2(content.right() - allow_w, btn_y), vec2(allow_w, btn_h));
                    let deny = Rect::from_min_size(pos2(allow.left() - 8.0 - deny_w, btn_y), vec2(deny_w, btn_h));
                    (deny, allow)
                };

                let alpha = if enabled { 1.0 } else { 0.5 };
                let sense = if enabled { Sense::click() } else { Sense::hover() };
                let deny_resp = ui
                    .interact(deny_rect, ui.scope_id().with("sm-deny"), sense)
                    .on_hover_cursor(if enabled { CursorIcon::PointingHand } else { CursorIcon::Default });
                ui.painter().rect(
                    deny_rect,
                    CornerRadius::same(4),
                    pal.input_background.gamma_multiply(alpha),
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                text::paint_aligned(
                    ui.painter(),
                    deny_rect.center(),
                    Align2::CENTER_CENTER,
                    &deny_label,
                    btn_style,
                    pal.text_primary.gamma_multiply(alpha),
                );

                let allow_resp = ui
                    .interact(allow_rect, ui.scope_id().with("sm-allow"), sense)
                    .on_hover_cursor(if enabled { CursorIcon::PointingHand } else { CursorIcon::Default });
                ui.painter().rect_filled(
                    allow_rect,
                    CornerRadius::same(4),
                    pal.looks_secondary.gamma_multiply(alpha),
                );
                text::paint_aligned(
                    ui.painter(),
                    allow_rect.center(),
                    Align2::CENTER_CENTER,
                    &allow_label,
                    btn_style,
                    Color32::WHITE.gamma_multiply(alpha),
                );

                if enabled {
                    if deny_resp.clicked() {
                        decision = Some((false, false));
                    } else if allow_resp.clicked() {
                        decision = Some((true, sm.unsandboxed));
                    }
                }

                ui.allocate_rect(
                    Rect::from_min_size(content.min, vec2(content.width(), btn_y + btn_h + 24.0 - content.top())),
                    Sense::hover(),
                );
            });
        });

        if frame_res.close && enabled && decision.is_none() {
            decision = Some((false, false));
        }
    }

    if let Some((allowed, unsandboxed)) = decision {
        rt.send(Command::Raw {
            method: "tw.securityManagerResponse".into(),
            args_json: format!("[{prompt_id},{allowed},{unsandboxed}]"),
        });
        state.modals.close_security_manager(prompt_id);
    }
}

fn paragraph(ui: &Ui, content: Rect, y: f32, value: &str, pal: &Palette) -> f32 {
    let galley = text::layout(
        ui.ctx(),
        value,
        TextStyle::gui(15.0),
        Overflow::Wrap(content.width()),
    );
    let h = galley.size.y;
    galley.paint(ui.painter(), pos2(content.left(), y), pal.text_primary);
    h + 12.0
}

fn url_box(ui: &Ui, content: Rect, y: f32, url: &str, pal: &Palette) -> f32 {
    let display = if url.len() > 240 {
        let end = url.floor_char_boundary(240);
        format!("{}…", &url[..end])
    } else {
        url.to_owned()
    };
    let galley = text::layout(
        ui.ctx(),
        &display,
        TextStyle::new(text::Font::Monospace, 13.0),
        Overflow::Wrap((content.width() - 16.0).max(60.0)),
    );
    let h = (galley.size.y + 16.0).max(34.0);
    let rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), h));
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        pal.ui_secondary,
        Stroke::new(1.0, pal.ui_black_transparent),
        StrokeKind::Inside,
    );
    galley.paint(ui.painter(), pos2(rect.left() + 8.0, rect.top() + 8.0), pal.text_primary);
    h + 12.0
}

fn danger_box(ui: &Ui, content: Rect, y: f32, value: &str, pal: &Palette) -> f32 {
    let galley = text::layout(
        ui.ctx(),
        value,
        TextStyle::gui(14.0),
        Overflow::Wrap((content.width() - 16.0).max(60.0)),
    );
    let h = galley.size.y + 16.0;
    let rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), h));
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(255, 81, 81, 64),
        Stroke::new(1.0, Color32::from_rgb(255, 0, 0)),
        StrokeKind::Inside,
    );
    galley.paint(ui.painter(), pos2(rect.left() + 8.0, rect.top() + 8.0), pal.text_primary);
    h + 12.0
}
