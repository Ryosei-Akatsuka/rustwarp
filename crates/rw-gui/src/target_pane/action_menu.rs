//! `components/action-menu/action-menu.jsx` の移植。
//!
//! 丸いメインボタンと、ホバーで上に伸びる追加ボタン。
//! 開閉のタイミングは CSS / JS の値そのまま:
//! - マウスが外れてから 300ms で閉じ始める（`CLOSE_DELAY`）
//! - 3〜4 ボタンは CSS `max-height: 0 -> 1000px` over 1s により ~150ms で展開
//! - ボタンを押した瞬間は `forceHidden` + 0s スナップで即座に閉じる

use std::time::Duration;

use egui::{Color32, CornerRadius, ImageSource, Pos2, Rect, Sense, Ui, Vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, EditorTab};
use rw_theme::Theme;

use super::widgets::{
    self, MAIN_BUTTON, MORE_BUTTON, TooltipPlace, extensions_primary, looks_secondary_dark,
    looks_transparent,
};

const CLOSE_DELAY: f64 = 0.300;
const ANIMATION_TIME: f32 = 0.15;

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

pub(crate) fn apply_hd_upload(ctx: &egui::Context, kind: &str, spec: &mut ActionMenuSpec) {
    let Some(settings) = rw_addons::Addons::settings_for(ctx) else {
        return;
    };
    if !settings.enabled("better-img-uploads") {
        return;
    }
    let method = match kind {
        "sprite" => "uploadHdSprite",
        "costume" => "uploadHdCostume",
        "backdrop" => "uploadHdBackdrop",
        _ => return,
    };
    let fitting = settings.hd_upload_fitting();
    let args_json = serde_json::json!([fitting]).to_string();
    spec.more.insert(
        0,
        MoreButton {
            title: rw_i18n::addon_msg_or("better-img-uploads/upload", "HD Upload").to_string(),
            icon: rw_addons::stage::hd_upload_icon(),
            action: widgets::raw(method, args_json),
        },
    );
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
    // Upstream `paint-by-default/userscript.js` swaps only title and click action; main_icon stays unchanged.
    spec.title.clone_from(&button.title);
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

    let main_size = main_rect.width().min(main_rect.height()).max(20.0);
    let more_size = (main_size * (MORE_BUTTON / MAIN_BUTTON)).round().max(18.0);
    let total_h = more_size * spec.more.len() as f32;
    let factor = ui.ctx().animate_bool_with_time_and_easing(
        id.with("open"),
        state.open && !state.force_hidden,
        ANIMATION_TIME,
        egui::emath::easing::cubic_out,
    );
    let revealed = total_h * factor;
    let menu_rect = Rect::from_min_max(
        Pos2::new(
            main_rect.center().x - more_size / 2.0,
            main_rect.top() - revealed,
        ),
        Pos2::new(main_rect.center().x + more_size / 2.0, main_rect.top()),
    );
    let cap_rect = Rect::from_min_max(
        Pos2::new(menu_rect.left(), menu_rect.top()),
        Pos2::new(menu_rect.right(), main_rect.top() + main_size / 2.0),
    );

    // コンテナ（メインボタン + 展開部）へのホバーで開き、離れて 300ms で閉じる。
    let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
    let mut hovered = pointer.is_some_and(|p| main_rect.contains(p));
    if state.open && !state.force_hidden {
        hovered |= pointer.is_some_and(|p| cap_rect.contains(p) || menu_rect.contains(p));
    }
    if hovered {
        state.close_at = None;
        if !state.open && !state.closed_by_click && !state.force_hidden {
            state.open = true;
            ui.ctx().request_repaint();
        }
    } else {
        state.closed_by_click = false;
        state.force_hidden = false;
    }
    if !hovered && state.open {
        if let Some(deadline) = state.close_at {
            let remaining = (deadline - now).max(0.0);
            if remaining <= 0.0 {
                state.open = false;
                state.close_at = None;
                ui.ctx().request_repaint();
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(remaining));
            }
        } else {
            state.close_at = Some(now + CLOSE_DELAY);
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(CLOSE_DELAY));
        }
    }

    let painter = ui.painter();
    let dark = looks_secondary_dark(theme);
    let accent = theme.looks_secondary;
    let hover_color = extensions_primary(theme);

    // 上に伸びる暗い帯とボタン（メインボタンより先に描き、`more-buttons-outer` 相当のクリップで滑らかに展開）。
    if factor > 0.001 && !state.force_hidden {
        let drawer_clip = cap_rect.intersect(ui.clip_rect());
        let drawer_painter = ui.painter().with_clip_rect(drawer_clip);
        drawer_painter.rect_filled(
            cap_rect,
            CornerRadius {
                nw: 36,
                ne: 36,
                sw: 0,
                se: 0,
            },
            dark,
        );
        let buttons_clip = menu_rect.intersect(ui.clip_rect());
        let buttons_painter = ui.painter().with_clip_rect(buttons_clip);
        for (i, button) in spec.more.iter().enumerate() {
            // 配列の先頭が一番上。メニュー上端と一緒にメインボタンから滑らかにせり上がる。
            let top = menu_rect.top() + more_size * i as f32;
            let rect =
                Rect::from_min_size(Pos2::new(menu_rect.left(), top), Vec2::splat(more_size));
            let hit_rect = rect.intersect(menu_rect);
            if !hit_rect.is_positive() {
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
                hit_rect,
                button_id,
                if hit_rect.height() >= more_size * 0.5 {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let is_hovered = response.hovered();
            buttons_painter.rect_filled(rect, radius, if is_hovered { hover_color } else { dark });
            let icon_rect =
                Rect::from_center_size(rect.center(), Vec2::splat((more_size - 14.0).max(12.0)));
            widgets::paint_icon_in(&buttons_painter, icon_rect, button.icon.clone());
            if is_hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                widgets::draw_tooltip(ui, rect, &button.title, spec.tooltip_place, theme);
            }
            if response.clicked() && !state.force_hidden {
                dispatch(app, rt, &button.action);
                snap_close(ui.ctx(), id, &mut state);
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
        main_size / 2.0 * scale + ring,
        looks_transparent(theme),
    );
    painter.circle_filled(center, main_size / 2.0 * scale, bg);
    let icon_rect =
        Rect::from_center_size(center, Vec2::splat(((main_size - 16.0).max(14.0)) * scale));
    if rw_i18n::is_rtl() {
        paint_icon_flipped(ui, icon_rect, spec.main_icon.clone());
    } else {
        widgets::paint_icon(ui, icon_rect, spec.main_icon.clone());
    }
    if main_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        widgets::draw_tooltip(ui, main_rect, &spec.title, spec.tooltip_place, theme);
    }
    if main_response.clicked() {
        dispatch(app, rt, &spec.main_action);
        snap_close(ui.ctx(), id, &mut state);
    }

    ui.data_mut(|d| d.insert_temp(id, state));
}

fn snap_close(ctx: &egui::Context, id: egui::Id, state: &mut MenuState) {
    state.open = false;
    state.close_at = None;
    state.force_hidden = true;
    state.closed_by_click = true;
    let _ = ctx.animate_bool_with_time(id.with("open"), false, 0.0);
    ctx.request_repaint();
}

fn paint_icon_flipped(ui: &Ui, rect: Rect, source: ImageSource<'static>) {
    let image = egui::Image::new(source);
    match image.load_for_size(ui.ctx(), rect.size()) {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let mut mesh = egui::epaint::Mesh::with_texture(texture.id);
            mesh.vertices = vec![
                egui::epaint::Vertex {
                    pos: rect.left_top(),
                    uv: egui::pos2(1.0, 0.0),
                    color: Color32::WHITE,
                },
                egui::epaint::Vertex {
                    pos: rect.right_top(),
                    uv: egui::pos2(0.0, 0.0),
                    color: Color32::WHITE,
                },
                egui::epaint::Vertex {
                    pos: rect.right_bottom(),
                    uv: egui::pos2(0.0, 1.0),
                    color: Color32::WHITE,
                },
                egui::epaint::Vertex {
                    pos: rect.left_bottom(),
                    uv: egui::pos2(1.0, 1.0),
                    color: Color32::WHITE,
                },
            ];
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            ui.painter().add(egui::Shape::mesh(mesh));
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => {
            ui.ctx().request_repaint();
        }
        Err(_) => {}
    }
}

fn dispatch(app: &mut AppState, rt: &mut dyn Runtime, action: &Command) {
    match action {
        Command::OpenLibrary { kind } => {
            app.modals.open_library(*kind);
        }
        Command::Raw { method, .. } => {
            match method.as_str() {
                "paintNewSprite" | "paintNewBackdrop" | "uploadBackdrop" | "uploadHdBackdrop" => {
                    app.tab = EditorTab::Costumes;
                }
                "surpriseSprite" => {
                    app.tab = EditorTab::Code;
                }
                "surpriseSound" | "uploadSound" | "recordSound" => {
                    app.select_last_sound_on_next_update = true;
                }
                _ => {}
            }
            rt.send(action.clone());
        }
        _ => {
            rt.send(action.clone());
        }
    }
}
