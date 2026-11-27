//! `components/action-menu/action-menu.jsx` の移植。
//!
//! 丸いメインボタンと、ホバーで上に伸びる追加ボタン。
//! 開閉のタイミングは CSS / JS の値そのまま:
//! - マウスが外れてから 300ms で閉じ始める（`CLOSE_DELAY`）
//! - `max-height` のトランジションは 1s
//! - ボタンを押した瞬間は `forceHidden` で中身を消す

use egui::{CornerRadius, ImageSource, Pos2, Rect, Sense, Ui, Vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::Theme;

use super::widgets::{
    self, MAIN_BUTTON, MORE_BUTTON, TooltipPlace, extensions_primary, looks_secondary_dark,
    looks_transparent,
};

const CLOSE_DELAY: f64 = 0.300;
const ANIMATION_TIME: f32 = 1.0;

pub struct MoreButton {
    pub title: String,
    pub icon: ImageSource<'static>,
    pub action: Command,
}

pub struct ActionMenuSpec {
    pub title: String,
    pub main_icon: ImageSource<'static>,
    pub main_action: Command,
    pub more: Vec<MoreButton>,
    pub tooltip_place: TooltipPlace,
}

pub(crate) fn apply_default(ctx: &egui::Context, kind: &str, spec: &mut ActionMenuSpec) {
    use rw_addons::stage::AddAsset;
    let Some(settings) = rw_addons::Addons::settings_for(ctx) else {
        return;
    };
    let prefix = match settings.default_add_asset(kind) {
        AddAsset::Library => return,
        AddAsset::Paint => "paintNew",
        AddAsset::Record => "record",
        AddAsset::Surprise => "surprise",
        AddAsset::Upload => "upload",
    };
    let Some(button) = spec.more.iter().find(|button| {
        matches!(&button.action, Command::Raw { method, .. } if method.starts_with(prefix))
    }) else {
        return;
    };
    spec.title.clone_from(&button.title);
    spec.main_icon = button.icon.clone();
    spec.main_action = button.action.clone();
}

#[derive(Clone, Default)]
struct MenuState {
    open: bool,
    close_at: Option<f64>,
    force_hidden: bool,
    /// クリックで閉じた後、マウスが外れるまで再展開しない（React の mouseenter 相当）。
    closed_by_click: bool,
}

pub fn show(
    ui: &mut Ui,
    id: egui::Id,
    main_rect: Rect,
    spec: &ActionMenuSpec,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
) {
    let now = ui.input(|i| i.time);
    let mut state = ui
        .data_mut(|d| d.get_temp::<MenuState>(id))
        .unwrap_or_default();
    if state.force_hidden {
        state.force_hidden = false;
    }

    let factor = ui
        .ctx()
        .animate_bool_with_time(id.with("open"), state.open, ANIMATION_TIME);
    let revealed = MORE_BUTTON * spec.more.len() as f32 * factor;
    let menu_rect = Rect::from_min_max(
        Pos2::new(
            main_rect.center().x - MORE_BUTTON / 2.0,
            main_rect.top() - revealed,
        ),
        Pos2::new(main_rect.center().x + MORE_BUTTON / 2.0, main_rect.top()),
    );
    let cap_rect = Rect::from_min_max(
        Pos2::new(menu_rect.left(), menu_rect.top()),
        Pos2::new(menu_rect.right(), main_rect.top() + MAIN_BUTTON / 2.0),
    );

    // コンテナ（メインボタン + 展開部）へのホバーで開き、離れて 300ms で閉じる。
    let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
    let mut hovered = pointer.map(|p| main_rect.contains(p)).unwrap_or(false);
    if state.open && !state.force_hidden {
        hovered |= pointer
            .map(|p| cap_rect.contains(p) || menu_rect.contains(p))
            .unwrap_or(false);
    }
    if hovered {
        state.close_at = None;
        if !state.open && !state.closed_by_click {
            state.open = true;
        }
    } else {
        state.closed_by_click = false;
    }
    if !hovered && state.open {
        match state.close_at {
            Some(deadline) if now >= deadline => {
                state.open = false;
                state.close_at = None;
            }
            Some(_) => {}
            None => state.close_at = Some(now + CLOSE_DELAY),
        }
    }

    let painter = ui.painter();
    let dark = looks_secondary_dark(theme);
    let accent = theme.looks_secondary;
    let hover_color = extensions_primary(theme);

    // 上に伸びる暗い帯とボタン（メインボタンより先に描く）。
    if factor > 0.001 && !state.force_hidden {
        painter.rect_filled(
            cap_rect,
            CornerRadius {
                nw: 36,
                ne: 36,
                sw: 0,
                se: 0,
            },
            dark,
        );
        for (i, button) in spec.more.iter().enumerate() {
            // 配列の先頭が一番上。下（メインボタン側）から伸びる。
            let top = main_rect.top() - MORE_BUTTON * (spec.more.len() - i) as f32;
            let rect =
                Rect::from_min_size(Pos2::new(menu_rect.left(), top), Vec2::splat(MORE_BUTTON));
            if rect.bottom() > main_rect.top() + 0.5 || rect.top() < menu_rect.top() - 0.5 {
                continue;
            }
            let radius = if i == 0 {
                CornerRadius {
                    nw: 36,
                    ne: 36,
                    sw: 0,
                    se: 0,
                }
            } else {
                CornerRadius::ZERO
            };
            let button_id = id.with(("more", i));
            let response = ui.interact(
                rect.intersect(menu_rect),
                button_id,
                if rect.height() >= MORE_BUTTON - 1.0 {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let is_hovered = response.hovered();
            painter.rect_filled(rect, radius, if is_hovered { hover_color } else { dark });
            let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(MORE_BUTTON - 16.0));
            widgets::paint_icon(ui, icon_rect, button.icon.clone());
            if is_hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                widgets::draw_tooltip(ui, rect, &button.title, spec.tooltip_place, theme);
            }
            if response.clicked() && !state.force_hidden {
                dispatch(app, rt, &button.action);
                state.open = false;
                state.close_at = None;
                state.force_hidden = true;
                state.closed_by_click = true;
            }
        }
    }

    // メインボタン
    let main_response = ui.interact(main_rect, id.with("main"), Sense::click());
    let main_hovered = main_response.hovered() && !state.force_hidden;
    let (bg, scale, ring) = if main_hovered {
        (hover_color, 1.1, 6.0)
    } else {
        (accent, 1.0, 4.0)
    };
    let center = main_rect.center();
    painter.circle_filled(
        center,
        MAIN_BUTTON / 2.0 * scale + ring,
        looks_transparent(theme),
    );
    painter.circle_filled(center, MAIN_BUTTON / 2.0 * scale, bg);
    let icon_rect = Rect::from_center_size(center, Vec2::splat((MAIN_BUTTON - 16.0) * scale));
    widgets::paint_icon(ui, icon_rect, spec.main_icon.clone());
    if main_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        widgets::draw_tooltip(ui, main_rect, &spec.title, spec.tooltip_place, theme);
    }
    if main_response.clicked() {
        dispatch(app, rt, &spec.main_action);
        state.open = false;
        state.close_at = None;
        state.force_hidden = true;
        state.closed_by_click = true;
    }

    ui.data_mut(|d| d.insert_temp(id, state));
}

fn dispatch(app: &mut AppState, rt: &mut dyn Runtime, action: &Command) {
    if let Command::OpenLibrary { kind } = action {
        app.modals.open_library(*kind);
    } else {
        rt.send(action.clone());
    }
}
