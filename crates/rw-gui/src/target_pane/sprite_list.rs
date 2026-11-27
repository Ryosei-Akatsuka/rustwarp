//! `components/sprite-selector/sprite-list.jsx`。
//!
//! 5 列のスプライトタイル。ドラッグで並べ替え（`reorderTarget`）、
//! 右クリックで複製 / 書き出し / 削除。

use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Target};
use rw_theme::Theme;

use super::selector_item::{self, ItemOptions};
use super::widgets::{self, json_string, raw};
use super::{ContextMenuItem, thumbnails};

const MARGIN: f32 = 4.0;
const TILE_HEIGHT: f32 = 64.0;
const ROW_HEIGHT: f32 = TILE_HEIGHT + MARGIN * 2.0;

#[derive(Clone, Default)]
struct ScrollState {
    offset: f32,
}

#[derive(Clone, Default)]
struct DragState {
    from: usize,
    active: bool,
    pos: Pos2,
}

pub fn show(
    ui: &mut Ui,
    list_rect: Rect,
    sprites: &[Target],
    selected: Option<&str>,
    state: &AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
) {
    if list_rect.width() <= 0.0 || list_rect.height() <= 0.0 {
        return;
    }
    let scroll_id = ui.make_persistent_id("sprite_list_scroll");
    let drag_id = ui.make_persistent_id("sprite_list_drag");
    let menu_id = egui::Id::unique("rw_sprite_context_menu");

    let content_w = list_rect.width() - MARGIN * 2.0;
    let tile_w = (content_w / 5.0 - MARGIN * 2.0).clamp(64.0, 96.0);
    let step_x = tile_w + MARGIN * 2.0;
    let columns = 5usize;
    let rows = sprites.len().div_ceil(columns);
    let content_h = MARGIN + rows as f32 * ROW_HEIGHT + MARGIN;

    let mut scroll = ui
        .data(|d| d.get_temp::<ScrollState>(scroll_id))
        .unwrap_or_default();
    let hover_pos = ui.ctx().input(|i| i.pointer.hover_pos());
    if hover_pos.map(|p| list_rect.contains(p)).unwrap_or(false) {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            scroll.offset -= delta;
        }
    }
    let max_scroll = (content_h - list_rect.height()).max(0.0);
    scroll.offset = scroll.offset.clamp(0.0, max_scroll);
    ui.data_mut(|d| d.insert_temp(scroll_id, scroll.clone()));

    let painter = ui.painter().with_clip_rect(list_rect);
    let mut drag = ui
        .data(|d| d.get_temp::<DragState>(drag_id))
        .unwrap_or_default();
    let mut drag_from: Option<usize> = None;

    for (index, sprite) in sprites.iter().enumerate() {
        let col = index % columns;
        let row = index / columns;
        let x = list_rect.left() + MARGIN + col as f32 * step_x;
        let y = list_rect.top() + MARGIN + row as f32 * ROW_HEIGHT - scroll.offset;
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(tile_w, TILE_HEIGHT));
        if rect.bottom() < list_rect.top() || rect.top() > list_rect.bottom() {
            continue;
        }
        let item_id = ui.make_persistent_id(("sprite_tile", &sprite.id));
        let thumbnail = thumbnails::source(state, &sprite.id, sprite.current_costume);
        let options = ItemOptions {
            name: &sprite.name,
            details: None,
            number: None,
            selected: selected == Some(sprite.id.as_str()),
            show_delete: rw_addons::Addons::settings_for(ui.ctx())
                .is_none_or(|settings| settings.show_asset_delete(rw_addons::theme::AssetKind::Sprite)),
            thumbnail,
            placeholder: None,
        };
        let item = selector_item::draw(ui, &painter, rect, item_id, &options, theme);

        if item.delete_clicked {
            rt.send(raw(
                "deleteSprite",
                format!("[{}]", json_string(&sprite.id)),
            ));
            continue;
        }
        if item.response.secondary_clicked()
            && let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos())
        {
            let id = sprite.id.clone();
            super::widgets::open_context_menu(
                ui,
                menu_id,
                pos,
                vec![
                    ContextMenuItem {
                        label: rw_i18n::t(
                            "gui.spriteSelectorItem.contextMenuDuplicate",
                            "duplicate",
                        ),
                        dangerous: false,
                        bordered: false,
                        command: raw(
                            "duplicateSprite",
                            format!("[{}]", json_string(&id)),
                        ),
                    },
                    ContextMenuItem {
                        label: rw_i18n::t("gui.spriteSelectorItem.contextMenuExport", "export"),
                        dangerous: false,
                        bordered: false,
                        command: raw(
                            "exportSprite",
                            format!("[{}]", json_string(&id)),
                        ),
                    },
                    ContextMenuItem {
                        label: rw_i18n::t("gui.spriteSelectorItem.contextMenuDelete", "delete"),
                        dangerous: true,
                        bordered: true,
                        command: raw(
                            "deleteSprite",
                            format!("[{}]", json_string(&id)),
                        ),
                    },
                ],
            );
        }
        if item.response.drag_started() {
            crate::backpack::drag_sprite(ui.ctx(), &sprite.id);
            drag = DragState {
                from: index,
                active: true,
                pos: rect.center(),
            };
            drag_from = Some(index);
        }
        if item.response.dragged()
            && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
        {
            drag.pos = p;
            drag.active = true;
            drag_from = Some(drag.from);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if item.response.drag_stopped()
            && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
        {
            let target = index_at(p, list_rect, scroll.offset, tile_w, sprites.len());
            if !crate::backpack::is_drop_area(ui.ctx(), p) && target != drag.from {
                // scratch-gui: ステージを数えないよう +1 した 1 始まりの index。
                rt.send(raw(
                    "reorderTarget",
                    format!(
                        "[{},{}]",
                        drag.from + 1,
                        target + 1
                    ),
                ));
            }
            drag.active = false;
        }
        if item.response.clicked() && !item.response.dragged() {
            if ui.input(|input| input.modifiers.shift) {
                rw_addons::Addons::move_sprite_to_front(ui.ctx(), &sprite.id);
            }
            rt.send(Command::SetEditingTarget {
                id: sprite.id.clone(),
            });
        }
        crate::backpack::accept(
            ui.ctx(), rect.intersect(list_rect), Some(&sprite.id),
            &[crate::backpack::Kind::Costume, crate::backpack::Kind::Sound, crate::backpack::Kind::Script],
            Some(egui::pos2(30.0 / 0.675, 30.0 / 0.675)),
        );

        // ドラッグ中のドロップ先ハイライト
        if drag.active && drag_from.is_some() {
            if let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                let target = index_at(p, list_rect, scroll.offset, tile_w, sprites.len());
                if target == index {
                    painter.rect_stroke(
                        rect.expand(2.0),
                        10.0,
                        Stroke::new(2.0, theme.looks_secondary),
                        StrokeKind::Outside,
                    );
                }
            }
            // 元の場所は 15% の黒（`.placeholder > .sprite`）
            if drag.from == index {
                painter.rect_filled(rect, 8.0, Color32::from_rgba_unmultiplied(0, 0, 0, 38));
            }
        }
    }

    // ドラッグ中のフローティングタイル
    if drag.active {
        let rect = Rect::from_center_size(drag.pos, Vec2::new(tile_w, TILE_HEIGHT));
        painter.rect_filled(rect, 8.0, Color32::from_white_alpha(230));
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(2.0, theme.looks_secondary),
            StrokeKind::Inside,
        );
        if let Some(sprite) = sprites.get(drag.from)
            && let Some(source) = thumbnails::source(state, &sprite.id, sprite.current_costume)
        {
            widgets::paint_image_contained(
                ui,
                Rect::from_center_size(rect.center(), Vec2::splat(32.0)),
                source,
            );
        }
    }
    if !drag.active {
        drag.from = 0;
    }
    ui.data_mut(|d| d.insert_temp(drag_id, drag));

    widgets::show_context_menu(ui, menu_id, theme, rt);
}

fn index_at(pos: Pos2, list_rect: Rect, scroll: f32, tile_w: f32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let step_x = tile_w + MARGIN * 2.0;
    let local_x = (pos.x - list_rect.left() - MARGIN).max(0.0);
    let local_y = (pos.y - list_rect.top() - MARGIN + scroll).max(0.0);
    let col = (local_x / step_x) as usize;
    let row = (local_y / ROW_HEIGHT) as usize;
    let index = row * 5 + col.min(4);
    index.min(count - 1)
}
