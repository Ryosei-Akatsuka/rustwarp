//! `components/tw-settings-modal/` の再現。
//!
//! 設定値は `rw_core::SettingsState` に保持し、変更時に scratch-vm のメソッドを
//! `Command::Raw` / `Command::SetFramerate` / `Command::SetInterpolation` で送る。
//! メソッド名の一覧は `modals.rs` の冒頭にある。

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, ModalKind, SettingsState};
use rw_theme::Theme;

use super::frame::{self, Palette};

pub const WIDTH: f32 = 750.0;
const SIDE_PADDING: f32 = 36.0;
const TOP_PADDING: f32 = 24.0;

struct SettingText {
    label: &'static str,
    help: &'static str,
    slug: &'static str,
}

fn texts() -> [SettingText; 9] {
    [
        SettingText {
            label: "60 FPS (Custom FPS)",
            help: "Runs scripts 60 times per second instead of 30. Most projects will not work properly with this enabled. You should try Interpolation with 60 FPS mode disabled if that is the case. {customFramerate}.",
            slug: "custom-fps",
        },
        SettingText {
            label: "Interpolation",
            help: "Makes projects appear smoother by interpolating sprite motion. Interpolation should not be used on 3D projects, raytracers, pen projects, and laggy projects as interpolation will make them run slower without making them appear smoother.",
            slug: "interpolation",
        },
        SettingText {
            label: "High Quality Pen",
            help: "Allows pen projects to render at higher resolutions and disables some coordinate rounding in the editor. Not all projects benefit from this setting and it may impact performance.",
            slug: "high-quality-pen",
        },
        SettingText {
            label: "Warp Timer",
            help: "Makes scripts check if they are stuck in a long or infinite loop and run at a low framerate instead of getting stuck until the loop finishes. This fixes most crashes but has a significant performance impact, so it's only enabled by default in the editor.",
            slug: "warp-timer",
        },
        SettingText {
            label: "Infinite Clones",
            help: "Disables Scratch's 300 clone limit.",
            slug: "infinite-clones",
        },
        SettingText {
            label: "Remove Fencing",
            help: "Allows sprites to move offscreen, become as large or as small as they want, and makes touching blocks work offscreen.",
            slug: "remove-fencing",
        },
        SettingText {
            label: "Remove Miscellaneous Limits",
            help: "Removes sound effect limits and pen size limits.",
            slug: "remove-misc-limits",
        },
        SettingText {
            label: "Custom Stage Size:",
            help: "Changes the size of the Scratch stage from 480x360 to something else. Try 640x360 to make the stage widescreen. Very few projects will handle this properly.",
            slug: "custom-stage-size",
        },
        SettingText {
            label: "Disable Compiler",
            help: "Disables the TurboWarp compiler. You may want to enable this while editing projects so that scripts update immediately. Otherwise, you should never enable this.",
            slug: "disable-compiler",
        },
    ]
}

/// 設定モーダルを 1 フレーム描く。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    // カスタム FPS プロンプトの結果を反映する。
    if let Some(pending) = state.modals.settings.pending_framerate_prompt {
        if let Some(outcome) = state.modals.take_prompt_result_matching(pending) {
            if let Ok(fps) = outcome.value.trim().parse::<f32>() {
                if fps.is_finite() && fps > 0.0 {
                    state.modals.settings.framerate = fps;
                    rt.send(Command::Raw {
                        method: "setFramerate".into(),
                        args_json: serde_json::to_string(&[fps]).unwrap_or_default(),
                    });
                }
            }
            state.modals.settings.pending_framerate_prompt = None;
        } else if !state.modals.is_open(ModalKind::Prompt) {
            // キャンセルされた
            state.modals.settings.pending_framerate_prompt = None;
        }
    }

    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t("tw.settingsModal.title", "Advanced Settings"))
        .width(WIDTH);
    let max_body_height = (ctx.content_rect().height() - 250.0).max(150.0);

    let close;
    let mut needs_framerate_prompt = false;
    {
        let settings = &mut state.modals.settings;
        let frame = frame::modal(ctx, theme, "settings-modal", &spec, |ui, body| {
            let content_width = body.width() - SIDE_PADDING * 2.0;
            let content_rect = Rect::from_min_size(
                pos2(body.left() + SIDE_PADDING, body.top() + TOP_PADDING),
                vec2(content_width, body.height() - TOP_PADDING),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_body_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        let t = texts();
                        let mut wants_framerate_prompt = false;

                        header(
                            ui,
                            content_width,
                            &pal,
                            &rw_i18n::t("tw.settingsModal.featured", "Featured"),
                        );
                        wants_framerate_prompt |= boolean_setting(
                            ui,
                            content_width,
                            settings,
                            0,
                            &t[0],
                            &pal,
                            rt,
                            SettingKind::Framerate,
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            1,
                            &t[1],
                            &pal,
                            rt,
                            SettingKind::Interpolation,
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            2,
                            &t[2],
                            &pal,
                            rt,
                            SettingKind::HighQualityPen,
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            3,
                            &t[3],
                            &pal,
                            rt,
                            SettingKind::WarpTimer,
                        );

                        header(
                            ui,
                            content_width,
                            &pal,
                            &rw_i18n::t("tw.settingsModal.removeLimits", "Remove Limits"),
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            4,
                            &t[4],
                            &pal,
                            rt,
                            SettingKind::InfiniteClones,
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            5,
                            &t[5],
                            &pal,
                            rt,
                            SettingKind::RemoveFencing,
                        );
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            6,
                            &t[6],
                            &pal,
                            rt,
                            SettingKind::RemoveLimits,
                        );

                        header(
                            ui,
                            content_width,
                            &pal,
                            &rw_i18n::t("tw.settingsModal.dangerZone", "Danger Zone"),
                        );

                        custom_stage_size(ui, content_width, settings, &t[7], &pal, rt);
                        boolean_setting(
                            ui,
                            content_width,
                            settings,
                            8,
                            &t[8],
                            &pal,
                            rt,
                            SettingKind::DisableCompiler,
                        );
                        store_project_options(ui, content_width, &pal, rt);

                        needs_framerate_prompt = wants_framerate_prompt;
                    });
            });
        });
        close = frame.close;
    }

    if close {
        state.modals.close();
    }

    if needs_framerate_prompt {
        open_framerate_prompt(state, rt);
    }
}

#[derive(Clone, Copy)]
enum SettingKind {
    Framerate,
    Interpolation,
    HighQualityPen,
    WarpTimer,
    InfiniteClones,
    RemoveFencing,
    RemoveLimits,
    DisableCompiler,
}

fn value(settings: &SettingsState, kind: SettingKind) -> bool {
    match kind {
        SettingKind::Framerate => settings.framerate != 30.0,
        SettingKind::Interpolation => settings.interpolation,
        SettingKind::HighQualityPen => settings.high_quality_pen,
        SettingKind::WarpTimer => settings.warp_timer,
        SettingKind::InfiniteClones => settings.infinite_clones,
        SettingKind::RemoveFencing => settings.remove_fencing,
        SettingKind::RemoveLimits => settings.remove_misc_limits,
        SettingKind::DisableCompiler => settings.disable_compiler,
    }
}

fn set_value(settings: &mut SettingsState, kind: SettingKind, on: bool, rt: &mut dyn Runtime) {
    match kind {
        SettingKind::Framerate => {
            settings.framerate = if on { 60.0 } else { 30.0 };
            rt.send(Command::SetFramerate {
                fps: settings.framerate as u32,
            });
        }
        SettingKind::Interpolation => {
            settings.interpolation = on;
            rt.send(Command::SetInterpolation { enabled: on });
        }
        SettingKind::HighQualityPen => {
            settings.high_quality_pen = on;
            raw(
                rt,
                "renderer.setUseHighQualityRender",
                serde_json::json!([on]),
            );
        }
        SettingKind::WarpTimer => {
            settings.warp_timer = on;
            raw(
                rt,
                "setCompilerOptions",
                serde_json::json!([{ "warpTimer": on }]),
            );
        }
        SettingKind::InfiniteClones => {
            settings.infinite_clones = on;
            let max_clones = if on {
                serde_json::Value::Null
            } else {
                serde_json::json!(300)
            };
            raw(
                rt,
                "setRuntimeOptions",
                serde_json::json!([{ "maxClones": max_clones }]),
            );
        }
        SettingKind::RemoveFencing => {
            settings.remove_fencing = on;
            raw(
                rt,
                "setRuntimeOptions",
                serde_json::json!([{ "fencing": !on }]),
            );
        }
        SettingKind::RemoveLimits => {
            settings.remove_misc_limits = on;
            raw(
                rt,
                "setRuntimeOptions",
                serde_json::json!([{ "miscLimits": !on }]),
            );
        }
        SettingKind::DisableCompiler => {
            settings.disable_compiler = on;
            raw(
                rt,
                "setCompilerOptions",
                serde_json::json!([{ "enabled": !on }]),
            );
        }
    }
}

fn raw(rt: &mut dyn Runtime, method: &str, args: serde_json::Value) {
    rt.send(Command::Raw {
        method: method.into(),
        args_json: serde_json::to_string(&args).unwrap_or_default(),
    });
}

fn header(ui: &mut Ui, width: f32, pal: &Palette, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let label_rect = Rect::from_min_size(
        pos2(rect.left(), rect.top() + 4.0),
        vec2(rect.width(), 20.0),
    );
    let galley = ui.ctx().fonts_mut(|f| {
        f.layout_no_wrap(
            text.to_owned(),
            FontId::proportional(16.0),
            pal.text_primary,
        )
    });
    let width_used = galley.size().x;
    ui.painter()
        .galley(label_rect.min, galley, pal.text_primary);
    let y = label_rect.center().y;
    let start = label_rect.left() + width_used + 16.0;
    let mut x = start;
    while x < rect.right() {
        let end = (x + 3.0).min(rect.right());
        ui.painter().line_segment(
            [pos2(x, y), pos2(end, y)],
            Stroke::new(1.0, pal.ui_tertiary),
        );
        x += 6.0;
    }
}

fn boolean_setting(
    ui: &mut Ui,
    width: f32,
    settings: &mut SettingsState,
    index: usize,
    text: &SettingText,
    pal: &Palette,
    rt: &mut dyn Runtime,
    kind: SettingKind,
) -> bool {
    let mut wants_framerate_prompt = false;
    let on = value(settings, kind);
    let help_open = settings.help_open[index];
    let detail_height = if help_open {
        help_height(ui, width - 32.0, text.help) + if index == 0 { 22.0 } else { 0.0 }
    } else {
        0.0
    };
    let row_height = 48.0 + detail_height + if help_open { 8.0 } else { 0.0 };
    ui.add_space(4.0);
    let (row, _) = ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
    let hovered = ui.rect_contains_pointer(row);
    let fill = if hovered {
        pal.badge_border
    } else if on {
        pal.badge_background
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(row, CornerRadius::same(4), fill);

    let label_rect = Rect::from_min_size(
        pos2(row.left() + 16.0, row.top() + 8.0),
        vec2(row.width() - 32.0, 32.0),
    );
    let check = Rect::from_center_size(
        pos2(label_rect.left() + 9.0, label_rect.center().y),
        vec2(18.0, 18.0),
    );
    let font = FontId::proportional(16.0);
    let galley = ui
        .ctx()
        .fonts_mut(|f| f.layout_no_wrap(text.label.to_owned(), font, pal.text_primary));
    let text_x = check.right() + 8.0;
    let mut clicked = ui
        .interact(
            Rect::from_min_size(
                pos2(check.left(), label_rect.top()),
                vec2(text_x + galley.size().x - check.left(), 32.0),
            ),
            ui.id().with(("setting", index)),
            Sense::click(),
        )
        .clicked();
    if frame::checkbox(ui, check, on, pal, &format!("setting-check-{index}")) {
        clicked = true;
    }
    ui.painter().galley(
        pos2(text_x, label_rect.center().y - galley.size().y / 2.0),
        galley.clone(),
        pal.text_primary,
    );
    let help_rect = Rect::from_center_size(
        pos2(text_x + galley.size().x + 8.0 + 10.0, label_rect.center().y),
        vec2(20.0, 20.0),
    );
    frame::image_fit(
        ui,
        help_rect,
        rw_theme::gui_asset!("components/tw-settings-modal/help-icon.svg"),
    );
    let help_resp = ui.interact(
        help_rect,
        ui.id().with(("setting-help", index)),
        Sense::click(),
    );
    if help_resp.clicked() {
        settings.help_open[index] = !settings.help_open[index];
    }

    // `onHelp` の title 属性は egui のツールチップで代用（実装は省略）。

    if help_open {
        let detail = Rect::from_min_size(
            pos2(row.left() + 16.0, label_rect.bottom()),
            vec2(row.width() - 32.0, detail_height),
        );
        let detail_height = frame::text_wrapped(ui, detail, text.help, 16.0, pal.text_primary);
        let mut y = detail.top() + detail_height + 2.0;
        if index == 0 {
            let label = rw_i18n::t(
                "tw.settingsModal.fpsHelp.customFramerate",
                "Click to use a framerate other than 30 or 60",
            );
            let link_rect = Rect::from_min_size(pos2(detail.left(), y), vec2(detail.width(), 20.0));
            let resp = ui.interact(
                link_rect,
                ui.id().with(("custom-fps-link", index)),
                Sense::click(),
            );
            frame::text_left(ui, link_rect, &label, 16.0, pal.text_primary);
            if resp.clicked() {
                wants_framerate_prompt = true;
            }
            y += 22.0;
        }
        let learn = rw_i18n::t("gui.alerts.cloudInfoLearnMore", "Learn more.");
        let link_rect = Rect::from_min_size(pos2(detail.left(), y), vec2(100.0, 20.0));
        let resp = ui.interact(
            link_rect,
            ui.id().with(("learn-more", index)),
            Sense::click(),
        );
        ui.painter().text(
            link_rect.min,
            Align2::LEFT_TOP,
            &learn,
            FontId::proportional(16.0),
            pal.text_primary,
        );
        if resp.clicked() {
            open_url(rt, &format!("https://docs.turbowarp.org/{}", text.slug));
        }
    }

    if clicked {
        set_value(settings, kind, !on, rt);
    }
    wants_framerate_prompt
}

fn help_height(ui: &Ui, width: f32, text: &str) -> f32 {
    let galley = ui.ctx().fonts_mut(|f| {
        f.layout(
            text.to_owned(),
            FontId::proportional(16.0),
            Color32::WHITE,
            width,
        )
    });
    galley.size().y + 24.0
}

fn open_url(rt: &mut dyn Runtime, url: &str) {
    rt.send(Command::Raw {
        method: "openURL".into(),
        args_json: serde_json::to_string(&[url]).unwrap_or_default(),
    });
}

fn custom_stage_size(
    ui: &mut Ui,
    width: f32,
    settings: &mut SettingsState,
    text: &SettingText,
    pal: &Palette,
    rt: &mut dyn Runtime,
) {
    let on = settings.custom_stage_size_enabled();
    let help_open = settings.help_open[7];
    let warning = settings.stage_width >= 1000 || settings.stage_height >= 1000;
    let detail_height = if help_open {
        help_height(ui, width - 32.0, text.help)
    } else {
        0.0
    };
    let warning_height = if warning {
        help_height(ui, width - 32.0, "warning") + 8.0
    } else {
        0.0
    };
    let row_height = 48.0 + detail_height + warning_height + if help_open { 8.0 } else { 0.0 };
    ui.add_space(4.0);
    let (row, _) = ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
    let hovered = ui.rect_contains_pointer(row);
    let fill = if hovered {
        pal.badge_border
    } else if on {
        pal.badge_background
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(row, CornerRadius::same(4), fill);

    let label_rect = Rect::from_min_size(
        pos2(row.left() + 16.0, row.top() + 8.0),
        vec2(row.width() - 32.0, 32.0),
    );
    let font = FontId::proportional(16.0);
    let galley = ui
        .ctx()
        .fonts_mut(|f| f.layout_no_wrap(text.label.to_owned(), font, pal.text_primary));
    ui.painter().galley(
        pos2(
            label_rect.left(),
            label_rect.center().y - galley.size().y / 2.0,
        ),
        galley.clone(),
        pal.text_primary,
    );
    let mut x = label_rect.left() + galley.size().x + 8.0;
    let input =
        |x: f32| Rect::from_center_size(pos2(x + 40.0, label_rect.center().y), vec2(80.0, 32.0));

    let width_rect = input(x);
    let width_commit = stage_size_input(
        ui,
        width_rect,
        &mut settings.stage_width_text,
        pal,
        "stage-width-input",
    );
    x += 80.0 + 8.0;
    ui.painter().text(
        pos2(x, label_rect.center().y),
        Align2::LEFT_CENTER,
        "×",
        FontId::proportional(16.0),
        pal.text_primary,
    );
    x += 16.0;
    let height_rect = input(x);
    let height_commit = stage_size_input(
        ui,
        height_rect,
        &mut settings.stage_height_text,
        pal,
        "stage-height-input",
    );
    x += 80.0 + 8.0;

    if width_commit || height_commit {
        if let Ok(value) = settings.stage_width_text.trim().parse::<i32>() {
            settings.stage_width = value.clamp(0, 1024);
        }
        if let Ok(value) = settings.stage_height_text.trim().parse::<i32>() {
            settings.stage_height = value.clamp(0, 1024);
        }
        settings.stage_width_text = settings.stage_width.to_string();
        settings.stage_height_text = settings.stage_height.to_string();
        send_stage_size(settings, rt);
    }
    let help_rect = Rect::from_center_size(pos2(x + 10.0, label_rect.center().y), vec2(20.0, 20.0));
    frame::image_fit(
        ui,
        help_rect,
        rw_theme::gui_asset!("components/tw-settings-modal/help-icon.svg"),
    );
    let help_resp = ui.interact(help_rect, ui.id().with("stage-size-help"), Sense::click());
    if help_resp.clicked() {
        settings.help_open[7] = !settings.help_open[7];
    }

    let mut bottom = label_rect.bottom();
    if help_open {
        let detail = Rect::from_min_size(
            pos2(row.left() + 16.0, bottom),
            vec2(row.width() - 32.0, detail_height),
        );
        let h = frame::text_wrapped(ui, detail, text.help, 16.0, pal.text_primary);
        bottom += h + 2.0;
        let learn = rw_i18n::t("gui.alerts.cloudInfoLearnMore", "Learn more.");
        let link_rect = Rect::from_min_size(pos2(detail.left(), bottom), vec2(100.0, 20.0));
        let resp = ui.interact(link_rect, ui.id().with("stage-learn-more"), Sense::click());
        ui.painter().text(
            link_rect.min,
            Align2::LEFT_TOP,
            &learn,
            FontId::proportional(16.0),
            pal.text_primary,
        );
        if resp.clicked() {
            open_url(rt, &format!("https://docs.turbowarp.org/{}", text.slug));
        }
        bottom += 22.0;
    }

    if warning {
        let warning_rect = Rect::from_min_size(
            pos2(row.left() + 16.0, bottom + 4.0),
            vec2(row.width() - 32.0, warning_height),
        );
        ui.painter().rect_filled(
            warning_rect,
            CornerRadius::same(4),
            Color32::from_rgb(233, 233, 53),
        );
        frame::text_wrapped(
            ui,
            warning_rect.shrink2(vec2(16.0, 8.0)),
            "Using a custom stage size this large is not recommended! Instead, use a lower size with the same aspect ratio and let fullscreen mode upscale it to match the user's display.",
            16.0,
            pal.text_primary,
        );
    }
}

fn send_stage_size(settings: &SettingsState, rt: &mut dyn Runtime) {
    raw(
        rt,
        "setStageSize",
        serde_json::json!([settings.stage_width, settings.stage_height]),
    );
}

/// `components/forms/input.css` の丸い数値入力。Enter / フォーカス喪失で確定する。
fn stage_size_input(ui: &mut Ui, rect: Rect, text: &mut String, pal: &Palette, id: &str) -> bool {
    ui.painter().rect(
        rect,
        CornerRadius::same(16),
        pal.ui_white,
        Stroke::new(1.0, pal.ui_black_transparent),
        StrokeKind::Inside,
    );
    let resp = ui.put(
        rect.shrink2(vec2(8.0, 0.0)),
        egui::TextEdit::singleline(text)
            .id(egui::Id::new(id))
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(10.0))
            .text_color(pal.text_primary)
            .margin(egui::Margin::ZERO)
            .align(egui::Align2::CENTER_CENTER),
    );
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) || resp.lost_focus()
}

fn store_project_options(ui: &mut Ui, width: f32, pal: &Palette, rt: &mut dyn Runtime) {
    ui.add_space(4.0);
    let (row, _) = ui.allocate_exact_size(vec2(width, 118.0), Sense::hover());
    ui.painter()
        .rect_filled(row, CornerRadius::same(4), Color32::TRANSPARENT);
    let button = Rect::from_min_size(pos2(row.left() + 16.0, row.top() + 8.0), vec2(205.0, 34.0));
    let resp = ui.interact(
        button,
        ui.id().with("store-project-options"),
        Sense::click(),
    );
    ui.painter()
        .rect_filled(button, CornerRadius::same(4), pal.looks_secondary);
    ui.painter().text(
        button.center(),
        Align2::CENTER_CENTER,
        rw_i18n::t(
            "tw.settingsModal.storeProjectOptions",
            "Store settings in project",
        ),
        FontId::proportional(14.0),
        pal.ui_white,
    );
    if resp.clicked() {
        raw(rt, "storeProjectOptions", serde_json::json!([]));
    }
    let paragraph = Rect::from_min_size(
        pos2(row.left() + 16.0, button.bottom() + 12.0),
        vec2(row.width() - 32.0, 64.0),
    );
    frame::text_wrapped(
        ui,
        paragraph,
        &rw_i18n::t(
            "tw.settingsModal.storeProjectOptionsHelp",
            "Stores the selected settings in the project so they will be automatically applied when TurboWarp loads this project. Warp timer and disable compiler will not be saved.",
        ),
        16.0,
        pal.text_primary,
    );
}

/// 「カスタム FPS」リンクから呼ぶ。プロンプトを開く。
pub fn open_framerate_prompt(state: &mut AppState, rt: &mut dyn Runtime) {
    let _ = rt;
    let default = format!("{}", state.modals.settings.framerate);
    let id = state.modals.request_prompt(rw_core::PromptRequest::text(
        0,
        rw_i18n::t("tw.settingsModal.title", "Advanced Settings"),
        rw_i18n::t("tw.menuBar.newFramerate", "New framerate:"),
        default,
    ));
    state.modals.settings.pending_framerate_prompt = Some(id);
}
