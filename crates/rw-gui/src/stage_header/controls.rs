//! `components/green-flag`, `components/stop-all`, `components/turbo-mode`,
//! `components/controls` の再現。緑の旗・停止・Turbo Mode ラベルを並べる。

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Sense, Ui, pos2, vec2};
use rw_addons::{Addons, stage::ProjectMode};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::Theme;

use super::icons::{self, Filter, Icon};

/// `.green-flag` / `.stop-all` の 2rem。
pub const BUTTON_SIZE: f32 = 32.0;
/// アイコンの余白 `.green-flag { padding: 0.375rem }`。
const ICON_PADDING: f32 = 6.0;
/// `$control-primary`: hsla(38, 100%, 55%, 1)。
const CONTROL_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0xAB, 0x19);

/// コントロール列の高さ（ボタンと同じ 2rem）。
pub const HEIGHT: f32 = BUTTON_SIZE;

/// `origin`（左上）から緑の旗・停止ボタン・Turbo Mode を描く。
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
    let y = origin.y;
    let reverse = addons.is_some_and(|addons| addons.active().reverse_stage_controls());
    let step = if reverse { -BUTTON_SIZE } else { BUTTON_SIZE };
    let mut x = if reverse {
        origin.x - BUTTON_SIZE
    } else {
        origin.x
    };

    // 緑の旗
    let green_flag = Rect::from_min_size(pos2(x, y), vec2(BUTTON_SIZE, BUTTON_SIZE));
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
    if response.clicked()
        && !addons.is_some_and(|addons| addons.green_flag_click(ui.input(|input| input.modifiers)))
    {
        // TW: shift+クリックで Turbo Mode、右クリックで FPS 切り替え。
        let shift = ui.input(|i| i.modifiers.shift);
        if shift {
            rt.send(Command::SetTurboMode {
                enabled: !state.turbo,
            });
        } else {
            rt.send(Command::GreenFlag);
        }
    }
    x += step;
    if let Some(addons) = addons.filter(|addons| addons.active().enabled("pause")) {
        let rect = Rect::from_min_size(pos2(x, y), vec2(BUTTON_SIZE, BUTTON_SIZE));
        addons.show_pause_button(&mut super::row(ui, rect, reverse), theme);
        x += step;
    }

    // 停止
    let stop_all = Rect::from_min_size(pos2(x, y), vec2(BUTTON_SIZE, BUTTON_SIZE));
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
    x += step;

    let row = if reverse {
        Rect::from_min_max(
            pos2(ui.min_rect().left(), y),
            pos2(x + BUTTON_SIZE, y + HEIGHT),
        )
    } else {
        Rect::from_min_max(pos2(x, y), pos2(ui.max_rect().right(), y + HEIGHT))
    };
    let mut indicators = super::row(ui, row, reverse);
    if let Some(addons) = addons {
        addons.show_stage_indicators(&mut indicators, theme, state, mode);
        x = if reverse {
            indicators.min_rect().left() - BUTTON_SIZE
        } else {
            indicators.min_rect().right()
        };
    }

    // Turbo Mode（`.turbo-container { padding: 0.25rem }` + アイコンの 0.25rem マージン）
    if state.turbo {
        let icon = Rect::from_min_size(pos2(x + 8.0, y + 8.0), vec2(16.0, 16.0));
        icons::paint(ui, Icon::Turbo, Filter::None, theme.looks_secondary, icon);
        if !small {
            let label = rw_i18n::t("gui.turboMode.active", "Turbo Mode");
            ui.painter().text(
                pos2(icon.max.x + 4.0, y + HEIGHT / 2.0),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(10.0),
                CONTROL_PRIMARY,
            );
        }
    }
}
