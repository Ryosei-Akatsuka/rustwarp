//! `components/stage-header`, `components/green-flag`, `components/stop-all`,
//! `components/controls`, `components/turbo-mode`, `components/toggle-buttons` の再現。
//!
//! ヘッダーは `.stage-menu-wrapper` の矩形を受け取り、左に緑の旗 / 停止 /
//! Turbo Mode、右にステージサイズのトグルと全画面ボタンを CSS の値どおりに並べる。
//! 全画面時は `.stage-header-wrapper-overlay`（背景 `$fullscreen-accent`）になる。

use egui::{CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_addons::{Addons, stage::ProjectMode};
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
}

impl StageHeaderLayout {
    /// 通常のエディター用。`menu_rect` は `.stage-menu-wrapper` の矩形。
    pub fn editor(menu_rect: Rect, small: bool, show_fixed_large: bool) -> Self {
        Self {
            menu_rect,
            small,
            show_fixed_large,
            overlay: false,
        }
    }

    /// 全画面用。`menu_rect` はステージ幅で中央寄せした矩形。
    pub fn overlay(menu_rect: Rect, small: bool) -> Self {
        Self {
            menu_rect,
            small,
            show_fixed_large: false,
            overlay: true,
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
    show_inner(ui, state, rt, theme, layout, None);
}

pub fn show_with_addons(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
    addons: &mut Addons,
) {
    show_inner(ui, state, rt, theme, layout, Some(addons));
}

fn show_inner(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
    addons: Option<&mut Addons>,
) {
    if layout.overlay {
        // `.stage-header-wrapper-overlay { background-color: $fullscreen-accent }`
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, theme.fullscreen_accent);
        show_controls(ui, state, rt, theme, layout, addons.as_deref());
        let reverse = addons.is_some_and(|addons| addons.active().reverse_stage_controls());
        show_fullscreen_exit_button(ui, state, theme, layout, reverse);
    } else {
        if !addons.as_deref().is_some_and(Addons::stage_hidden) {
            show_controls(ui, state, rt, theme, layout, addons.as_deref());
        }
        show_editor_buttons(ui, state, theme, layout, addons);
    }
}

pub fn show_player(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    menu: Rect,
) {
    show_controls(
        ui,
        state,
        rt,
        theme,
        StageHeaderLayout::editor(menu, false, false),
        None,
    );
    let rect = Rect::from_min_size(
        pos2(menu.right() - BUTTON_SIZE, menu_y(menu, BUTTON_SIZE)),
        vec2(BUTTON_SIZE, BUTTON_SIZE),
    );
    if fullscreen_button(ui, rect, Icon::Fullscreen, theme).clicked() {
        state.fullscreen = true;
    }
}

fn show_controls(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    layout: StageHeaderLayout,
    addons: Option<&Addons>,
) {
    let menu = layout.menu_rect;
    let y = menu_y(menu, controls::HEIGHT);
    let x = if addons.is_some_and(|addons| addons.active().reverse_stage_controls()) {
        menu.right()
    } else {
        menu.left()
    };
    // `.stage-menu-wrapper { padding-top/bottom: $space }` の中身は 28px だが、
    // ボタンは align-items: center で 44px の中央に置かれる。
    let mode = if layout.overlay {
        ProjectMode::Player
    } else {
        ProjectMode::Editor
    };
    controls::show_with_addons(ui, state, rt, theme, pos2(x, y), layout.small, mode, addons);
}

fn show_fullscreen_exit_button(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &Theme,
    layout: StageHeaderLayout,
    reverse: bool,
) {
    let menu = layout.menu_rect;
    let y = menu_y(menu, BUTTON_SIZE);
    let rect = Rect::from_min_size(
        pos2(
            if reverse {
                menu.left()
            } else {
                menu.right() - BUTTON_SIZE
            },
            y,
        ),
        vec2(BUTTON_SIZE, BUTTON_SIZE),
    );
    if fullscreen_button(ui, rect, Icon::Unfullscreen, theme).clicked() {
        state.fullscreen = false;
    }
}

fn show_editor_buttons(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &Theme,
    layout: StageHeaderLayout,
    addons: Option<&mut Addons>,
) {
    let menu = layout.menu_rect;
    let y = menu_y(menu, BUTTON_SIZE);
    let reverse = addons
        .as_deref()
        .is_some_and(|addons| addons.active().reverse_stage_controls() && !addons.stage_hidden());

    // 全画面ボタン（`.stage-size-row > div > .stage-button`）
    let fullscreen_rect = Rect::from_min_size(
        pos2(
            if reverse {
                menu.left()
            } else {
                menu.right() - BUTTON_SIZE
            },
            y,
        ),
        vec2(BUTTON_SIZE, BUTTON_SIZE),
    );
    if fullscreen_button(ui, fullscreen_rect, Icon::Fullscreen, theme).clicked() {
        state.fullscreen = true;
    }

    // `.stage-size-toggle-group { margin-right: .2rem }`
    let group_right = fullscreen_rect.min.x - TOGGLE_GAP;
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
    if reverse {
        buttons.reverse();
    }

    let group_width = BUTTON_SIZE * buttons.len() as f32;
    let group_left = if reverse {
        fullscreen_rect.right() + TOGGLE_GAP
    } else {
        group_right - group_width
    };
    // `.stage-size-row > * { background-color: $ui-white; border-radius: $form-radius }`
    let group_rect = Rect::from_min_size(pos2(group_left, y), vec2(group_width, BUTTON_SIZE));
    ui.painter()
        .rect_filled(group_rect, CornerRadius::same(4), theme.ui_white);

    for (index, (mode, icon)) in buttons.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(group_left + BUTTON_SIZE * index as f32, y),
            vec2(BUTTON_SIZE, BUTTON_SIZE),
        );
        // `.button:first-child { border-radius: $form-radius 0 0 $form-radius }`
        // `.button:last-child { border-radius: 0 $form-radius $form-radius 0 }`
        let last = index + 1 == buttons.len();
        let corners = CornerRadius {
            nw: if index == 0 { RADIUS } else { 0 },
            sw: if index == 0 { RADIUS } else { 0 },
            ne: if last { RADIUS } else { 0 },
            se: if last { RADIUS } else { 0 },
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
        // `.button { border: 1px solid $ui-black-transparent }`（隣接ボタンの右辺は省略）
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
        icons::paint(ui, *icon, filter, theme.looks_secondary, icon_rect);
        if response.clicked() {
            state.stage_size = *mode;
        }
    }
    let Some(addons) = addons else {
        return;
    };
    let hide_width = if addons.active().enabled("hide-stage") {
        BUTTON_SIZE
    } else {
        0.0
    };
    let width = hide_width + addons.stage_tools_width();
    if width > 0.0 {
        let left = if reverse {
            group_rect.right() + TOGGLE_GAP
        } else {
            group_left - TOGGLE_GAP - width
        };
        let mut tools = row(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(width, BUTTON_SIZE)),
            reverse,
        );
        addons.show_stage_hide_button(&mut tools, theme);
        addons.show_stage_tools(&mut tools, theme);
    }
}

pub(super) fn row(ui: &mut Ui, rect: Rect, reverse: bool) -> Ui {
    let layout = if reverse {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.spacing_mut().item_spacing.x = 0.0;
    child
}

/// `.stage-button`（全画面 / 全画面解除）。
fn fullscreen_button(ui: &mut Ui, rect: Rect, icon: Icon, theme: &Theme) -> Response {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("stage_fullscreen", icon as u8)),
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
    icons::paint(
        ui,
        icon,
        Filter::Gray,
        theme.looks_secondary,
        rect.shrink(STAGE_BUTTON_PADDING),
    );
    response
}
