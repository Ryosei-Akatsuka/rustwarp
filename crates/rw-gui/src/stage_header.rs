//! `components/stage-header`, `components/green-flag`, `components/stop-all`,
//! `components/controls`, `components/turbo-mode`, `components/toggle-buttons` の再現。
//!
//! ヘッダーは `.stage-menu-wrapper` の矩形を受け取り、左に緑の旗 / 停止 /
//! Turbo Mode、右にステージサイズのトグルと全画面ボタンを CSS の値どおりに並べる。
//! 全画面時は `.stage-header-wrapper-overlay`（背景 `$fullscreen-accent`）になる。

use egui::{CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, StageSizeMode};
use rw_theme::{Theme, metrics};

pub mod controls;
pub mod icons;

use icons::{Filter, Icon};

/// `$stage-menu-height` = 2.75rem。
pub const HEADER_HEIGHT: f32 = metrics::STAGE_MENU_HEIGHT;
/// `.stage-button { width: calc(2rem + 2px) }`。
const BUTTON_SIZE: f32 = 34.0;
/// `.stage-button { padding: 0.375rem }` + border 1px。
const STAGE_BUTTON_PADDING: f32 = 7.0;
/// `.button { padding: 0.25rem }` + border 1px。
const TOGGLE_PADDING: f32 = 5.0;
/// `.stage-size-toggle-group { margin-right: .2rem }`。
const TOGGLE_GAP: f32 = 0.2 * rw_theme::REM;
/// `$form-radius` = `calc($space / 2)` = 4px。
const RADIUS: u8 = 4;

/// ステージヘッダーを描くための矩形と状態。
#[derive(Clone, Copy, Debug)]
pub struct StageHeaderLayout {
    /// `.stage-menu-wrapper` の矩形。通常はヘッダー全幅、全画面ではステージ幅で中央寄せ。
    pub menu_rect: Rect,
    /// 解決済みのステージ表示サイズが small か（`.stage-controls` の isSmall）。
    pub small: bool,
    /// `showFixedLargeSize`（固定 large ステージを選べるか）。
    pub show_fixed_large: bool,
    /// 全画面 / 埋め込み用のオーバーレイヘッダーか（`.stage-header-wrapper-overlay`）。
    pub overlay: bool,
    /// 埋め込みモードか（`.stage-header-wrapper-overlay.embedded` — 背景透明 + 設定ボタン対応）。
    pub embedded: bool,
}

impl StageHeaderLayout {
    /// 通常のエディター用。`menu_rect` は `.stage-menu-wrapper` の矩形。
    pub fn editor(menu_rect: Rect, small: bool, show_fixed_large: bool) -> Self {
        Self {
            menu_rect,
            small,
            show_fixed_large,
            overlay: false,
            embedded: false,
        }
    }

    /// 全画面用。`menu_rect` はステージ幅で中央寄せした矩形。
    pub fn overlay(menu_rect: Rect, small: bool) -> Self {
        Self {
            menu_rect,
            small,
            show_fixed_large: false,
            overlay: true,
            embedded: false,
        }
    }

    /// 埋め込みモード用。`menu_rect` はステージ幅で中央寄せした矩形。
    pub fn embedded(menu_rect: Rect) -> Self {
        Self {
            menu_rect,
            small: false,
            show_fixed_large: false,
            overlay: true,
            embedded: true,
        }
    }
}

/// CSS の `getStageDimensions` と同じく、ヘッダーの最小幅の基準になる値を返す。
fn menu_y(menu_rect: Rect, height: f32) -> f32 {
    menu_rect.min.y + (menu_rect.height() - height) / 2.0
}

/// ステージヘッダーを描く。
pub fn show(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
) {
    show_with_pause(ui, state, rt, theme, layout, None::<fn(&mut Ui)>);
}

pub fn show_with_pause(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
    pause: Option<impl FnOnce(&mut Ui)>,
) {
    if layout.overlay {
        // `.stage-header-wrapper-overlay { background-color: $fullscreen-accent }`
        // `.stage-header-wrapper-overlay.embedded { background-color: transparent }`
        if !layout.embedded {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, theme.fullscreen_accent);
        }
        show_controls(ui, state, rt, theme, layout, pause);
        show_overlay_buttons(ui, state, theme, layout);
    } else {
        show_controls(ui, state, rt, theme, layout, pause);
        show_editor_buttons(ui, state, theme, layout);
    }
}

pub fn show_player(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    menu: Rect,
) {
    let rtl = rw_i18n::is_rtl();
    show_controls(
        ui,
        state,
        rt,
        theme,
        StageHeaderLayout::editor(menu, false, false),
        None::<fn(&mut Ui)>,
    );
    let x = if rtl {
        menu.left()
    } else {
        menu.right() - BUTTON_SIZE
    };
    let rect = Rect::from_min_size(pos2(x, menu_y(menu, BUTTON_SIZE)), vec2(BUTTON_SIZE, BUTTON_SIZE));
    if stage_button(ui, rect, Icon::Fullscreen, theme, rtl).clicked() {
        state.fullscreen = true;
    }
}

fn show_controls(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
    pause: Option<impl FnOnce(&mut Ui)>,
) {
    let rtl = rw_i18n::is_rtl();
    let menu = layout.menu_rect;
    let y = menu_y(menu, controls::HEIGHT);
    let x = if rtl { menu.max.x } else { menu.min.x };
    // `.stage-menu-wrapper { padding-top/bottom: $space }` の中身は 28px だが、
    // ボタンは align-items: center で 44px の中央に置かれる。
    controls::show(ui, state, rt, theme, pos2(x, y), layout.small, pause);
}

fn show_overlay_buttons(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &Theme,
    layout: StageHeaderLayout,
) {
    let rtl = rw_i18n::is_rtl();
    let menu = layout.menu_rect;
    let y = menu_y(menu, BUTTON_SIZE);

    let fs_x = if rtl {
        menu.min.x
    } else {
        menu.max.x - BUTTON_SIZE
    };
    let fs_rect = Rect::from_min_size(pos2(fs_x, y), vec2(BUTTON_SIZE, BUTTON_SIZE));
    let fs_icon = if state.fullscreen {
        Icon::Unfullscreen
    } else {
        Icon::Fullscreen
    };
    if stage_button(ui, fs_rect, fs_icon, theme, rtl).clicked() {
        state.fullscreen = !state.fullscreen;
    }

    // Embedded settings button (`?settings-button`)
    if layout.embedded && state.settings_button {
        let settings_x = if rtl {
            fs_rect.max.x + TOGGLE_GAP
        } else {
            fs_rect.min.x - TOGGLE_GAP - BUTTON_SIZE
        };
        let settings_rect = Rect::from_min_size(pos2(settings_x, y), vec2(BUTTON_SIZE, BUTTON_SIZE));
        if stage_button(ui, settings_rect, Icon::Settings, theme, rtl).clicked() {
            state.modals.open(rw_core::ModalKind::Settings);
        }
    }
}

fn show_editor_buttons(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &Theme,
    layout: StageHeaderLayout,
) {
    let rtl = rw_i18n::is_rtl();
    let menu = layout.menu_rect;
    let y = menu_y(menu, BUTTON_SIZE);

    // 全画面ボタン（`.stage-size-row > div > .stage-button`）
    let fullscreen_x = if rtl {
        menu.min.x
    } else {
        menu.max.x - BUTTON_SIZE
    };
    let fullscreen_rect = Rect::from_min_size(
        pos2(fullscreen_x, y),
        vec2(BUTTON_SIZE, BUTTON_SIZE),
    );
    if stage_button(ui, fullscreen_rect, Icon::Fullscreen, theme, rtl).clicked() {
        state.fullscreen = true;
    }

    // `.stage-size-toggle-group { margin-right: .2rem }` (LTR) / `margin-left: .2rem` (RTL)
    let mut buttons: Vec<(StageSizeMode, Icon)> = vec![
        (StageSizeMode::Small, Icon::SmallStage),
        (
            StageSizeMode::Full,
            if layout.show_fixed_large {
                Icon::FullStage
            } else {
                Icon::LargeStage
            },
        ),
    ];
    if layout.show_fixed_large {
        buttons.insert(1, (StageSizeMode::Large, Icon::LargeStage));
    }

    let group_width = BUTTON_SIZE * buttons.len() as f32;
    let group_left = if rtl {
        fullscreen_rect.max.x + TOGGLE_GAP
    } else {
        fullscreen_rect.min.x - TOGGLE_GAP - group_width
    };
    // `.stage-size-row > * { background-color: $ui-white; border-radius: $form-radius }`
    let group_rect = Rect::from_min_size(pos2(group_left, y), vec2(group_width, BUTTON_SIZE));
    ui.painter()
        .rect_filled(group_rect, CornerRadius::same(4), theme.ui_white);

    let count = buttons.len();
    for (index, (mode, icon)) in buttons.iter().enumerate() {
        // In RTL, first button (Small) is rightmost, last button (Full) is leftmost.
        let visual_index = if rtl { count - 1 - index } else { index };
        let rect = Rect::from_min_size(
            pos2(group_left + BUTTON_SIZE * visual_index as f32, y),
            vec2(BUTTON_SIZE, BUTTON_SIZE),
        );
        let is_leftmost = visual_index == 0;
        let is_rightmost = visual_index + 1 == count;
        let corners = CornerRadius {
            nw: if is_leftmost { RADIUS } else { 0 },
            sw: if is_leftmost { RADIUS } else { 0 },
            ne: if is_rightmost { RADIUS } else { 0 },
            se: if is_rightmost { RADIUS } else { 0 },
        };
        let id = ui.scope_id().with(("stage_size_toggle", index));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = state.stage_size == *mode;
        if selected {
            // `.button[aria-pressed='true'] { background-color: $looks-light-transparent }`
            ui.painter()
                .rect_filled(rect, corners, theme.looks_light_transparent);
        }
        // `.button { border: 1px solid $ui-black-transparent }`
        ui.painter().rect_stroke(
            rect,
            corners,
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        let filter = if selected {
            Filter::Accent
        } else {
            Filter::Gray
        };
        let icon_rect = rect.shrink(TOGGLE_PADDING);
        if rtl {
            icons::paint_flipped(ui, *icon, filter, theme.looks_secondary, icon_rect);
        } else {
            icons::paint(ui, *icon, filter, theme.looks_secondary, icon_rect);
        }
        if response.clicked() {
            state.stage_size = *mode;
        }
    }
}

/// `.stage-button`（全画面 / 全画面解除 / 設定）。
fn stage_button(ui: &mut Ui, rect: Rect, icon: Icon, theme: &Theme, rtl: bool) -> Response {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("stage_header_btn", icon as u8)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), theme.ui_white);
    if response.is_pointer_button_down_on() {
        // `.stage-button:active { background-color: $looks-transparent }`
        painter.rect_filled(rect, CornerRadius::same(4), theme.looks_transparent);
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    // `.stage-button-icon { filter: $filter-icon-gray }`
    let icon_rect = rect.shrink(STAGE_BUTTON_PADDING);
    if rtl {
        icons::paint_flipped(ui, icon, Filter::Gray, theme.looks_secondary, icon_rect);
    } else {
        icons::paint(ui, icon, Filter::Gray, theme.looks_secondary, icon_rect);
    }
    response
}
