//! `components/green-flag`, `components/stop-all`, `components/turbo-mode`,
//! `components/tw-framerate-indicator`, `components/controls` の再現。
//! 緑の旗・停止・Turbo Mode・FPS / Interpolation ラベルを並べる。

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Ui, pos2, vec2};
use rw_addons::{Addons, stage::ProjectMode};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::{
    Theme,
    text::{self, TextStyle},
};

use super::icons::{self, Filter, Icon};

/// `.green-flag` / `.stop-all` の 2rem。
pub const BUTTON_SIZE: f32 = 32.0;
/// アイコンの余白 `.green-flag { padding: 0.375rem }`。
const ICON_PADDING: f32 = 6.0;

/// コントロール列の高さ（ボタンと同じ 2rem）。
pub const HEIGHT: f32 = BUTTON_SIZE;

/// `origin`（LTR なら左上、RTL なら右上）から緑の旗・停止ボタン・Turbo Mode・FPS/Interpolation を描く。
pub fn show(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    origin: Pos2,
    small: bool,
) {
    show_with_addons(
        ui,
        state,
        rt,
        theme,
        origin,
        small,
        ProjectMode::Editor,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_with_addons(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    origin: Pos2,
    small: bool,
    mode: ProjectMode,
    addons: Option<&Addons>,
) {
    let rtl = rw_i18n::is_rtl();
    let reverse = addons.is_some_and(|addons| addons.active().reverse_stage_controls());
    let flow_rtl = rtl ^ reverse;
    let y = origin.y;
    let mut cursor = origin.x;

    let next_rect = |cursor: &mut f32, w: f32, h: f32, y_offset: f32| -> Rect {
        if flow_rtl {
            *cursor -= w;
            Rect::from_min_size(pos2(*cursor, y + y_offset), vec2(w, h))
        } else {
            let rect = Rect::from_min_size(pos2(*cursor, y + y_offset), vec2(w, h));
            *cursor += w;
            rect
        }
    };

    // 緑の旗
    let green_flag = next_rect(&mut cursor, BUTTON_SIZE, BUTTON_SIZE, 0.0);
    let response = ui
        .interact(green_flag, ui.scope_id().with("green_flag"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if state.running {
        ui.painter()
            .rect_filled(green_flag, CornerRadius::same(4), theme.looks_transparent);
    } else if response.hovered() {
        ui.painter().rect_filled(
            green_flag,
            CornerRadius::same(4),
            theme.looks_light_transparent,
        );
    }
    icons::paint(
        ui,
        Icon::GreenFlag,
        Filter::None,
        theme.looks_secondary,
        green_flag.shrink(ICON_PADDING),
    );
    let left_clicked = response.clicked();
    let right_clicked = response.secondary_clicked();
    if (left_clicked || right_clicked)
        && !addons.is_some_and(|addons| addons.green_flag_click(ui.input(|input| input.modifiers)))
    {
        // `containers/controls.jsx`:
        // shift+click toggles Turbo Mode; alt+click or right-click toggles 30/60 FPS.
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        if shift || alt || right_clicked {
            if shift {
                rt.send(Command::SetTurboMode {
                    enabled: !state.turbo,
                });
            }
            if alt || right_clicked {
                let fps = if (state.modals.settings.framerate - 30.0).abs() < 0.001 {
                    60
                } else {
                    30
                };
                rt.send(Command::SetFramerate { fps });
            }
        } else {
            state.has_started = true;
            rt.send(Command::GreenFlag);
        }
    }

    if let Some(addons) = addons.filter(|addons| addons.active().enabled("pause")) {
        let rect = next_rect(&mut cursor, BUTTON_SIZE, BUTTON_SIZE, 0.0);
        addons.show_pause_button(&mut super::row(ui, rect, flow_rtl), theme);
    }

    // 停止
    let stop_all = next_rect(&mut cursor, BUTTON_SIZE, BUTTON_SIZE, 0.0);
    let response = ui
        .interact(stop_all, ui.scope_id().with("stop_all"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(
            stop_all,
            CornerRadius::same(4),
            theme.looks_light_transparent,
        );
    }
    // `.stop-all { opacity: 0.5 }`、実行中は `.is-active { opacity: 1 }`。
    let opacity = if state.running { 255 } else { 128 };
    icons::paint_tinted(
        ui,
        Icon::StopAll,
        Filter::None,
        theme.looks_secondary,
        stop_all.shrink(ICON_PADDING),
        Color32::from_white_alpha(opacity),
    );
    if response.clicked() {
        rt.send(Command::StopAll);
    }

    if let Some(addons) = addons {
        let row = if flow_rtl {
            Rect::from_min_max(
                pos2(ui.max_rect().left().min(cursor), y),
                pos2(cursor, y + HEIGHT),
            )
        } else {
            Rect::from_min_max(
                pos2(cursor, y),
                pos2(ui.max_rect().right().max(cursor), y + HEIGHT),
            )
        };
        let mut indicators = super::row(ui, row, flow_rtl);
        addons.show_stage_indicators(&mut indicators, theme, state, mode);
        if indicators.min_rect().width() > 0.0 {
            cursor = if flow_rtl {
                indicators.min_rect().left()
            } else {
                indicators.min_rect().right()
            };
        }
    }

    let hide_siblings = addons.is_some_and(|addons| addons.vol_slider_hover_expanded(ui.ctx()));

    let indicator_style = TextStyle::gui(10.0).bold();

    // Turbo Mode（`.turbo-container { padding: 0.25rem }` + `.turbo-icon { margin: 0.25rem }`）
    if state.turbo {
        let label = if small {
            None
        } else {
            Some(rw_i18n::t("gui.turboMode.active", "Turbo Mode"))
        };
        let label_w = label
            .as_deref()
            .map(|s| text::measure(ui.ctx(), s, indicator_style).x)
            .unwrap_or(0.0);
        // container padding 4+4 + icon 16 + icon margin 4+4 + label_w
        let total_w = 32.0 + label_w;
        let container = next_rect(&mut cursor, total_w, HEIGHT, 0.0);
        if !hide_siblings {
            let icon = if rtl {
                Rect::from_min_size(pos2(container.right() - 8.0 - 16.0, y + 8.0), vec2(16.0, 16.0))
            } else {
                Rect::from_min_size(pos2(container.left() + 8.0, y + 8.0), vec2(16.0, 16.0))
            };
            icons::paint(ui, Icon::Turbo, Filter::None, theme.looks_secondary, icon);
            if let Some(label) = label {
                let (pos, align) = if rtl {
                    (pos2(icon.left() - 4.0, y + HEIGHT / 2.0), Align2::RIGHT_CENTER)
                } else {
                    (pos2(icon.right() + 4.0, y + HEIGHT / 2.0), Align2::LEFT_CENTER)
                };
                text::paint_aligned(
                    ui.painter(),
                    pos,
                    align,
                    label,
                    indicator_style,
                    theme.control_primary,
                );
            }
        }
    }

    // Framerate / Interpolation indicator (`components/tw-framerate-indicator/`):
    // hidden when `!isSmall` is false (small stage mode).
    if !small {
        let fps = state.modals.settings.framerate;
        // 0 means "at monitor refresh rate" and 30 is default; neither is displayed.
        if (fps - 30.0).abs() > 0.001 && fps.abs() > 0.001 {
            let fps_str = format_framerate(fps);
            let label = rw_i18n::t_args("tw.fps", "{framerate} FPS", &[("framerate", &fps_str)]);
            let text_w = text::measure(ui.ctx(), &label, indicator_style).x;
            let container = next_rect(&mut cursor, text_w + 8.0, HEIGHT, 0.0);
            text::paint_aligned(
                ui.painter(),
                container.center(),
                Align2::CENTER_CENTER,
                label,
                indicator_style,
                theme.control_primary,
            );
        }
        if state.modals.settings.interpolation {
            let label = rw_i18n::t("tw.interpolationEnabled", "Interpolation");
            let text_w = text::measure(ui.ctx(), &label, indicator_style).x;
            let container = next_rect(&mut cursor, text_w + 8.0, HEIGHT, 0.0);
            text::paint_aligned(
                ui.painter(),
                container.center(),
                Align2::CENTER_CENTER,
                label,
                indicator_style,
                theme.control_primary,
            );
        }
    }
}

fn format_framerate(fps: f32) -> String {
    if (fps - fps.round()).abs() < 0.001 {
        format!("{}", fps.round() as i64)
    } else {
        format!("{fps}")
    }
}
