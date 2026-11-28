//! `components/sprite-selector/sprite-list.jsx`。
//!
//! 5 列のスプライトタイル。ドラッグで並べ替え（`reorderTarget` / `folders`）、
//! 右クリックで複製 / 書き出し / 削除 / フォルダ操作。

use egui::{Color32, DragAndDrop, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use rw_addons::folders::{self, DisplayItem};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, ConfirmRequest};
use rw_theme::Theme;

use super::folders_ui::{self, FolderTargetKind};
use super::selector_item::{self, ItemOptions};
use super::widgets::{self, MenuResult, json_string, raw};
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
    from_display: usize,
    active: bool,
    pos: Pos2,
}

#[derive(Clone)]
struct PendingBackpackConfirm {
    request_id: u64,
    sprite_ids: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    list_rect: Rect,
    sprite_indices: &[usize],
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    drop_targets: &mut Vec<(String, [f32; 4])>,
    mut sprite_props: Option<&mut bool>,
) {
    if list_rect.width() <= 0.0 || list_rect.height() <= 0.0 {
        return;
    }
    let settings = rw_addons::Addons::settings_for(ui.ctx());
    let folders_enabled = settings
        .as_deref()
        .is_some_and(|settings| settings.enabled("folders"));
    let search_id = ui.make_persistent_id("sprite-list-search");
    let (list_rect, query) =
        if settings.as_deref().is_some_and(|settings| settings.enabled("search-sprites")) {
            show_search(ui, list_rect, search_id, theme)
        } else {
            ui.data_mut(|data| data.remove::<String>(search_id));
            (list_rect, String::new())
        };

    // Snapshot minimal sprite metadata so `state` can be mutated cleanly for modals.
    struct SpriteEntry {
        id: String,
        name: String,
        current_costume: usize,
    }
    let sprites: Vec<SpriteEntry> = sprite_indices
        .iter()
        .filter_map(|&idx| state.targets.get(idx))
        .map(|t| SpriteEntry {
            id: t.id.clone(),
            name: t.name.clone(),
            current_costume: t.current_costume,
        })
        .collect();

    let selected = state.editing_target.clone();
    let selected_folder = selected
        .as_deref()
        .and_then(|sel| sprites.iter().find(|s| s.id == sel))
        .and_then(|s| folders::split_name(&s.name).0)
        .map(ToOwned::to_owned);

    let pane_id = ui.make_persistent_id("rw_folders_sprites");
    let mut pane = folders_ui::load_pane_state(
        ui,
        pane_id,
        state.thumbnail_project_gen,
        selected.clone(),
        selected_folder.as_deref(),
    );
    folders_ui::poll_folder_prompt(state, &mut pane, rt);

    // Handle backpack folder drop confirmation if user dragged a folder onto Backpack.
    let bp_confirm_id = ui.make_persistent_id("rw_backpack_folder_confirm_req");
    if let Some((folder_name, sprite_ids)) = crate::backpack::take_pending_folder_save(ui.ctx()) {
        let title = rw_i18n::addon_msg_or("folders/confirm-backpack-title", "Save Folder");
        let translated = rw_i18n::addon_msg_args(
            "folders/confirm-backpack-message",
            &[("folder", &folder_name)],
        );
        let message = if translated.is_empty() || translated == "folders/confirm-backpack-message" {
            format!("Save entire folder \"{folder_name}\" to backpack?")
        } else {
            translated
        };
        let req_id = state.modals.request_confirm(ConfirmRequest {
            id: 0,
            title: title.to_owned(),
            message,
            confirm_label: rw_i18n::t("gui.prompt.ok", "OK"),
            danger: false,
        });
        ui.data_mut(|d| {
            d.insert_temp(
                bp_confirm_id,
                PendingBackpackConfirm {
                    request_id: req_id,
                    sprite_ids,
                },
            )
        });
    }
    if let Some(pending) = ui.data(|d| d.get_temp::<PendingBackpackConfirm>(bp_confirm_id)) {
        if let Some(outcome) = state.modals.take_confirm_result() {
            if outcome.id == pending.request_id {
                if outcome.confirmed {
                    crate::backpack::save_sprites(ui.ctx(), &pending.sprite_ids);
                }
                ui.data_mut(|d| d.remove::<PendingBackpackConfirm>(bp_confirm_id));
            }
        } else if !state.modals.is_open(rw_core::ModalKind::Confirm) {
            ui.data_mut(|d| d.remove::<PendingBackpackConfirm>(bp_confirm_id));
        }
    }

    let names: Vec<&str> = sprites.iter().map(|s| s.name.as_str()).collect();
    let display_items = if let Some(settings) = settings.as_deref() {
        settings.folder_display_items(&names, &pane.open_folders)
    } else {
        names
            .iter()
            .enumerate()
            .map(|(real_index, &name)| DisplayItem::Item {
                real_index,
                label: name.to_owned(),
                in_folder: None,
            })
            .collect()
    };
    let all_folders = folders::all_folder_names(&display_items);

    let visible: Vec<(usize, &DisplayItem)> = display_items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            if query.is_empty() {
                return true;
            }
            match item {
                DisplayItem::Item { label, .. } => label.to_lowercase().contains(&query),
                DisplayItem::Folder { name, open, .. } => {
                    name.to_lowercase().contains(&query)
                        || folders_ui::folder_details(*open)
                            .to_lowercase()
                            .contains(&query)
                }
            }
        })
        .collect();

    let scroll_id = ui.make_persistent_id("sprite_list_scroll");
    let drag_id = ui.make_persistent_id("sprite_list_drag");
    let menu_id = egui::Id::unique("rw_sprite_context_menu");

    let content_w = list_rect.width() - MARGIN * 2.0;
    let columns = ((content_w / (64.0 + MARGIN * 2.0)).floor() as usize).max(1);
    let tile_w = (content_w / columns as f32 - MARGIN * 2.0).clamp(64.0, 96.0);
    let step_x = tile_w + MARGIN * 2.0;
    let rows = visible.len().div_ceil(columns);
    // `sprite-selector.css:67-70`: padding-top 4px, padding-bottom 8px.
    let content_h = MARGIN + rows as f32 * ROW_HEIGHT + 8.0;

    let mut scroll = ui
        .data(|d| d.get_temp::<ScrollState>(scroll_id))
        .unwrap_or_default();
    let hover_pos = ui.ctx().input(|i| i.pointer.hover_pos());
    if hover_pos.is_some_and(|p| list_rect.contains(p)) && !state.modals.any_modal_open() {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            scroll.offset -= delta;
        }
    }
    let max_scroll = (content_h - list_rect.height()).max(0.0);
    scroll.offset = scroll.offset.clamp(0.0, max_scroll).round();
    ui.data_mut(|d| d.insert_temp(scroll_id, scroll.clone()));

    // Request thumbnails only for visible rows + 1-row prefetch window (avoids 100-sprite bursts).
    if !visible.is_empty() {
        let first_row = ((scroll.offset - MARGIN) / ROW_HEIGHT).floor().max(0.0) as usize;
        let last_row =
            (((scroll.offset + list_rect.height()) / ROW_HEIGHT).ceil().max(0.0) as usize)
                .min(rows);
        let prefetch_start = first_row.saturating_sub(1) * columns;
        let prefetch_end = ((last_row + 1).min(rows) * columns).min(visible.len());
        let first_visible = first_row * columns;
        let end_visible = (last_row * columns).min(visible.len());
        // The host pops the newest queued job first. Submit prefetch work before
        // visible tiles and submit the visible tiles from bottom to top.
        let requests = visible
            .get(prefetch_start..first_visible)
            .unwrap_or(&[])
            .iter()
            .chain(visible.get(end_visible..prefetch_end).unwrap_or(&[]))
            .chain(visible.get(first_visible..end_visible).unwrap_or(&[]).iter().rev());
        for &(_, display_item) in requests {
            match display_item {
                DisplayItem::Item { real_index, .. } => {
                    if let Some(&target_idx) = sprite_indices.get(*real_index)
                        && let Some(target) = state.targets.get(target_idx)
                    {
                        thumbnails::request_target_current(ui.ctx(), target, state, rt);
                    }
                }
                DisplayItem::Folder {
                    open: false,
                    members,
                    ..
                } => {
                    for &member_idx in members.iter().take(4) {
                        if let Some(&target_idx) = sprite_indices.get(member_idx)
                            && let Some(target) = state.targets.get(target_idx)
                        {
                            thumbnails::request_target_current(ui.ctx(), target, state, rt);
                        }
                    }
                }
                DisplayItem::Folder { open: true, .. } => {}
            }
        }
    }

    let dragging_asset = DragAndDrop::payload::<crate::backpack::AssetSource>(ui.ctx());
    let dragging_backpack = widgets::is_dragging_backpack_item(ui.ctx());
    let drag_pointer = ui
        .ctx()
        .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
    let primary_released = ui
        .ctx()
        .input(|i| i.pointer.button_released(PointerButton::Primary));

    let painter = ui.painter().with_clip_rect(list_rect);
    // WP-3B: `.scroll-wrapper-dragging { background-color: $drop-highlight }`
    // (scratch-gui components/sprite-selector/sprite-selector.css:58-60).
    let block_drop_tint =
        state.dragging_block && drag_pointer.is_some_and(|p| list_rect.contains(p));
    let asset_drop_tint = (dragging_asset.is_some() || dragging_backpack)
        && drag_pointer.is_some_and(|p| list_rect.contains(p));
    if block_drop_tint {
        painter.rect_filled(list_rect, 0.0, theme.drop_highlight);
    } else if asset_drop_tint {
        painter.rect_filled(list_rect, 0.0, theme.drop_highlight.gamma_multiply(0.18));
    }
    // The tiles are transparent cards over the pane's `$ui-secondary`
    // (`sprite-selector.css:10`), which is what an idle tile label is painted on. A drop tint
    // repaints the pane, so the label falls back to the grayscale painter while it is shown.
    let pane_background = (!block_drop_tint
        && !asset_drop_tint
        && !crate::drop_zones::DropZones::file_drag_hovering(ui.ctx(), list_rect))
    .then_some(theme.ui_secondary);
    let mut drag = ui
        .data(|d| d.get_temp::<DragState>(drag_id))
        .unwrap_or_default();
    let mut drag_from: Option<usize> = None;

    let rtl = rw_i18n::is_rtl();
    for (vis_idx, &(disp_idx, display_item)) in visible.iter().enumerate() {
        let col = vis_idx % columns;
        let row = vis_idx / columns;
        let x = if rtl {
            list_rect.right() - 2.0 * MARGIN - tile_w - col as f32 * step_x
        } else {
            list_rect.left() + 2.0 * MARGIN + col as f32 * step_x
        };
        let y = list_rect.top() + 2.0 * MARGIN + row as f32 * ROW_HEIGHT - scroll.offset;
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(tile_w, TILE_HEIGHT));
        if rect.bottom() < list_rect.top() || rect.top() > list_rect.bottom() {
            continue;
        }

        match display_item {
            DisplayItem::Folder {
                name,
                occurrence,
                open,
                members,
            } => {
                let item_id = ui.make_persistent_id(("sprite_folder", name, occurrence));
                let details = folders_ui::folder_details(*open);
                let (thumbnail, collage) = if *open {
                    (Some(folders::folder_icon()), None)
                } else {
                    let mut slots = [None, None, None, None];
                    for (slot, &member_idx) in slots.iter_mut().zip(members.iter().take(4)) {
                        if let Some(sp) = sprites.get(member_idx) {
                            *slot = thumbnails::source(state, &sp.id, sp.current_costume);
                        }
                    }
                    (None, Some(slots))
                };
                let options = ItemOptions {
                    name,
                    details: Some(details),
                    number: None,
                    selected: false,
                    show_delete: false,
                    thumbnail,
                    placeholder: None,
                    background_tint: Some(folders::folder_color(name)),
                    collage,
                    hover_fill: None,
                    pane_background,
                };
                let item = selector_item::draw(ui, &painter, rect, item_id, &options, theme);

                if item.response.secondary_clicked()
                    && let Some(pos) = ui.ctx().pointer_interact_pos()
                {
                    folders_ui::open_folder_context_menu(ui, menu_id, pos, name);
                }
                if item.response.drag_started() {
                    let ids: Vec<String> = members
                        .iter()
                        .filter_map(|&idx| sprites.get(idx).map(|s| s.id.clone()))
                        .collect();
                    crate::backpack::drag_sprite_folder(ui.ctx(), name, ids);
                    drag = DragState {
                        from_display: disp_idx,
                        active: true,
                        pos: rect.center(),
                    };
                    drag_from = Some(disp_idx);
                }
                if item.response.dragged()
                    && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
                {
                    drag.pos = p;
                    drag.active = true;
                    drag_from = Some(drag.from_display);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if item.response.drag_stopped()
                    && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
                {
                    if list_rect.contains(p) && !crate::backpack::is_drop_area(ui.ctx(), p) {
                        let target_vis =
                            index_at(p, list_rect, scroll.offset, tile_w, columns, visible.len());
                        let target_disp = visible[target_vis].0;
                        if target_disp != drag.from_display
                            && let Some(plan) = folders::plan_reorder(
                                &display_items,
                                sprites.len(),
                                drag.from_display,
                                target_disp,
                            )
                        {
                            folders_ui::send_folder_reorder(
                                rt,
                                FolderTargetKind::Sprite,
                                None,
                                &plan,
                            );
                        }
                    }
                    drag.active = false;
                    widgets::clear_drag_preview(ui.ctx());
                }
                if item.response.clicked() && !item.response.dragged() {
                    if !pane.open_folders.remove(name) {
                        pane.open_folders.insert(name.clone());
                    }
                    ui.ctx().request_repaint();
                }

                if drag.active && drag_from.is_some() {
                    if let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                        let target_vis =
                            index_at(p, list_rect, scroll.offset, tile_w, columns, visible.len());
                        if target_vis == vis_idx {
                            painter.rect_stroke(
                                rect.expand(2.0),
                                10.0,
                                Stroke::new(2.0, theme.looks_secondary),
                                StrokeKind::Outside,
                            );
                        }
                    }
                    if drag.from_display == disp_idx {
                        painter.rect_filled(rect, 8.0, theme.ui_black_transparent);
                    }
                }
            }
            DisplayItem::Item {
                real_index,
                label,
                in_folder,
            } => {
                let Some(sprite) = sprites.get(*real_index) else {
                    continue;
                };
                let item_id = ui.make_persistent_id(("sprite_tile", &sprite.id));
                let is_selected = selected.as_deref() == Some(sprite.id.as_str());
                let is_raised = state.dragging_block && !is_selected;
                let visible_tile_pre = rect.intersect(list_rect);
                let raised_hovered =
                    is_raised && drag_pointer.is_some_and(|p| visible_tile_pre.contains(p));
                // WP-3B: `.raised` / `.raised:hover` (`scale(1.05)` + 500ms wiggle)
                // (scratch-gui components/sprite-selector/sprite-selector.css:88-112).
                let draw_rect = if is_raised {
                    widgets::raised_hover_rect(ui.ctx(), &sprite.id, rect, raised_hovered)
                } else {
                    rect
                };
                if let Some(alpha) = widgets::received_blocks_glow_alpha(ui.ctx(), &sprite.id) {
                    // WP-3B: `.receivedBlocks` 250ms `0 0 10px #7fff1e` glow
                    // (scratch-gui components/sprite-selector/sprite-selector.css:114-122).
                    let glow_painter = ui.painter().with_clip_rect(list_rect.expand(12.0));
                    widgets::paint_received_blocks_glow(
                        &glow_painter,
                        draw_rect,
                        egui::CornerRadius::same(8),
                        alpha,
                    );
                }
                let thumbnail = thumbnails::source(state, &sprite.id, sprite.current_costume);
                let options = ItemOptions {
                    name: label,
                    details: None,
                    number: None,
                    selected: is_selected,
                    show_delete: settings.as_deref().is_none_or(|settings| {
                        settings.show_asset_delete(rw_addons::theme::AssetKind::Sprite)
                    }),
                    thumbnail,
                    placeholder: None,
                    background_tint: if is_raised {
                        Some(theme.drop_highlight)
                    } else {
                        in_folder.as_deref().map(folders::folder_color)
                    },
                    collage: None,
                    hover_fill: is_raised.then_some(theme.drop_highlight),
                    pane_background,
                };
                let item = selector_item::draw(ui, &painter, draw_rect, item_id, &options, theme);

                let mut info_badge_clicked = false;
                if options.selected
                    && let Some(props_open) = sprite_props.as_deref_mut()
                {
                    let badge_size = 20.0;
                    let badge_pos = if rtl {
                        Pos2::new(rect.right() - badge_size + 4.0, rect.top() - 4.0)
                    } else {
                        Pos2::new(rect.left() - 4.0, rect.top() - 4.0)
                    };
                    let badge_rect = Rect::from_min_size(badge_pos, Vec2::splat(badge_size));
                    let badge_hit = badge_rect.intersect(list_rect);
                    if badge_hit.is_positive() {
                        let badge_resp = ui
                            .interact(badge_hit, item_id.with("sprite_props_info"), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(rw_i18n::addon_msg_or(
                                "sprite-properties/open-properties-panel-tooltip",
                                "Open properties panel",
                            ));
                        painter.circle_filled(
                            badge_rect.center(),
                            badge_size * 0.5 + 1.5,
                            widgets::looks_transparent(theme),
                        );
                        painter.circle_filled(
                            badge_rect.center(),
                            badge_size * 0.5,
                            theme.looks_secondary,
                        );
                        rw_addons::stage::sprite_info_icon()
                            .tint(Color32::WHITE)
                            .paint_at(
                                ui,
                                Rect::from_center_size(badge_rect.center(), Vec2::splat(14.0)),
                            );
                        if badge_resp.clicked() {
                            *props_open = !*props_open;
                            info_badge_clicked = true;
                        }
                    }
                    if !info_badge_clicked && item.response.double_clicked() {
                        *props_open = !*props_open;
                    }
                }

                if item.delete_clicked {
                    rt.send(raw(
                        "deleteSprite",
                        format!("[{}]", json_string(&sprite.id)),
                    ));
                    continue;
                }
                let menu_position =
                    if *real_index == 0 && crate::take_pixel_action(ui.ctx(), "context-sprite") {
                        Some(rect.center())
                    } else if item.response.secondary_clicked() {
                        ui.ctx().pointer_interact_pos()
                    } else {
                        None
                    };
                if let Some(pos) = menu_position {
                    let id = sprite.id.clone();
                    let mut items = vec![
                        ContextMenuItem {
                            label: rw_i18n::t(
                                "gui.spriteSelectorItem.contextMenuDuplicate",
                                "duplicate",
                            ),
                            dangerous: false,
                            bordered: false,
                            command: raw("duplicateSprite", format!("[{}]", json_string(&id))),
                            local_action: None,
                        },
                        ContextMenuItem {
                            label: rw_i18n::t("gui.spriteSelectorItem.contextMenuExport", "export"),
                            dangerous: false,
                            bordered: false,
                            command: raw("exportSprite", format!("[{}]", json_string(&id))),
                            local_action: None,
                        },
                        ContextMenuItem {
                            label: rw_i18n::t("gui.spriteSelectorItem.contextMenuDelete", "delete"),
                            dangerous: true,
                            bordered: true,
                            command: raw("deleteSprite", format!("[{}]", json_string(&id))),
                            local_action: None,
                        },
                    ];
                    if folders_enabled {
                        folders_ui::append_asset_folder_menu_items(
                            &mut items,
                            in_folder.as_deref(),
                            &all_folders,
                            &id,
                        );
                    }
                    super::widgets::open_context_menu(ui, menu_id, pos, items);
                }
                if item.response.drag_started() {
                    crate::backpack::drag_sprite(ui.ctx(), &sprite.id);
                    drag = DragState {
                        from_display: disp_idx,
                        active: true,
                        pos: rect.center(),
                    };
                    drag_from = Some(disp_idx);
                }
                if item.response.dragged()
                    && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
                {
                    drag.pos = p;
                    drag.active = true;
                    drag_from = Some(drag.from_display);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if item.response.drag_stopped()
                    && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
                {
                    if list_rect.contains(p) && !crate::backpack::is_drop_area(ui.ctx(), p) {
                        let target_vis =
                            index_at(p, list_rect, scroll.offset, tile_w, columns, visible.len());
                        let target_disp = visible[target_vis].0;
                        if target_disp != drag.from_display {
                            if folders_enabled {
                                if let Some(plan) = folders::plan_reorder(
                                    &display_items,
                                    sprites.len(),
                                    drag.from_display,
                                    target_disp,
                                ) {
                                    folders_ui::send_folder_reorder(
                                        rt,
                                        FolderTargetKind::Sprite,
                                        None,
                                        &plan,
                                    );
                                }
                            } else if let (
                                Some(DisplayItem::Item {
                                    real_index: from_real,
                                    ..
                                }),
                                Some(DisplayItem::Item {
                                    real_index: to_real,
                                    ..
                                }),
                            ) = (
                                display_items.get(drag.from_display),
                                display_items.get(target_disp),
                            ) && from_real != to_real
                            {
                                // scratch-gui: ステージを数えないよう +1 した 1 始まりの index。
                                rt.send(raw(
                                    "reorderTarget",
                                    format!("[{},{}]", from_real + 1, to_real + 1),
                                ));
                            }
                        }
                    }
                    drag.active = false;
                    widgets::clear_drag_preview(ui.ctx());
                }
                if !info_badge_clicked && item.response.clicked() && !item.response.dragged() {
                    if ui.input(|input| input.modifiers.shift) {
                        rw_addons::Addons::move_sprite_to_front(ui.ctx(), &sprite.id);
                    }
                    rt.send(Command::SetEditingTarget {
                        id: sprite.id.clone(),
                    });
                    rt.send(raw("highlightTarget", format!("[{}]", json_string(&sprite.id))));
                }
                let visible_rect = rect.intersect(list_rect);
                if visible_rect.is_positive() {
                    drop_targets.push((
                        sprite.id.clone(),
                        [
                            visible_rect.min.x,
                            visible_rect.min.y,
                            visible_rect.max.x,
                            visible_rect.max.y,
                        ],
                    ));
                    if state.dragging_block
                        && state.editing_target.as_deref() != Some(sprite.id.as_str())
                        && ui
                            .ctx()
                            .pointer_hover_pos()
                            .is_some_and(|p| visible_rect.contains(p))
                    {
                        painter.rect_stroke(
                            rect.expand(2.0),
                            10.0,
                            Stroke::new(2.0, theme.looks_secondary),
                            StrokeKind::Outside,
                        );
                    }
                }
                crate::backpack::accept(
                    ui.ctx(),
                    visible_rect,
                    Some(&sprite.id),
                    &[
                        crate::backpack::Kind::Costume,
                        crate::backpack::Kind::Sound,
                        crate::backpack::Kind::Script,
                    ],
                    Some(egui::pos2(30.0 / 0.675, 30.0 / 0.675)),
                );

                let visible_tile = rect.intersect(list_rect);
                let pointer_over_tile = drag_pointer.is_some_and(|p| visible_tile.contains(p));
                if (dragging_asset.is_some() || dragging_backpack) && pointer_over_tile {
                    painter.rect_filled(
                        rect,
                        8.0,
                        theme.drop_highlight.gamma_multiply(0.35),
                    );
                    painter.rect_stroke(
                        rect.expand(1.0),
                        9.0,
                        Stroke::new(2.0, theme.looks_secondary),
                        StrokeKind::Outside,
                    );
                }
                if let Some(asset) = &dragging_asset
                    && pointer_over_tile
                    && primary_released
                {
                    let method = match asset.kind {
                        crate::backpack::Kind::Costume => Some("shareCostumeToTarget"),
                        crate::backpack::Kind::Sound => Some("shareSoundToTarget"),
                        _ => None,
                    };
                    if let Some(method) = method {
                        rt.send(raw(
                            method,
                            serde_json::json!([asset.index, sprite.id]).to_string(),
                        ));
                        widgets::trigger_received_blocks_glow(ui.ctx(), &sprite.id);
                        DragAndDrop::clear_payload(ui.ctx());
                        widgets::clear_drag_preview(ui.ctx());
                        ui.ctx().request_repaint();
                    }
                }

                // ドラッグ中のドロップ先ハイライト
                if drag.active && drag_from.is_some() {
                    if let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
                        && list_rect.contains(p)
                    {
                        let target_vis =
                            index_at(p, list_rect, scroll.offset, tile_w, columns, visible.len());
                        if target_vis == vis_idx {
                            painter.rect_stroke(
                                rect.expand(2.0),
                                10.0,
                                Stroke::new(2.0, theme.looks_secondary),
                                StrokeKind::Outside,
                            );
                        }
                    }
                    // 元の場所は 15% の黒（`.placeholder > .sprite`）
                    if drag.from_display == disp_idx {
                        painter.rect_filled(rect, 8.0, theme.ui_black_transparent);
                    }
                }
            }
        }
    }

    // 可視スクロールバー（100 スプライト等でスクロール位置とドラッグ操作を提供）
    if max_scroll > 0.0 && list_rect.height() > 16.0 {
        let track_w = 6.0;
        let track_x = if rtl {
            list_rect.left() + 2.0
        } else {
            list_rect.right() - track_w - 2.0
        };
        let track = Rect::from_min_size(
            Pos2::new(track_x, list_rect.top() + 4.0),
            Vec2::new(track_w, (list_rect.height() - 8.0).max(16.0)),
        );
        let ratio = (list_rect.height() / content_h).clamp(0.1, 1.0);
        let thumb_h = (track.height() * ratio).max(20.0).min(track.height());
        let travel = (track.height() - thumb_h).max(1.0);
        let thumb_y = track.top() + (scroll.offset / max_scroll) * travel;
        let thumb = Rect::from_min_size(Pos2::new(track.left(), thumb_y), Vec2::new(track_w, thumb_h));
        let bar_resp = ui.interact(
            track.expand2(Vec2::new(3.0, 0.0)),
            scroll_id.with("scrollbar"),
            Sense::click_and_drag(),
        );
        if (bar_resp.dragged() || bar_resp.clicked())
            && !state.modals.any_modal_open()
            && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
        {
            let frac = ((p.y - track.top() - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
            scroll.offset = (frac * max_scroll).round();
            ui.data_mut(|d| d.insert_temp(scroll_id, scroll.clone()));
            ui.ctx().request_repaint();
        }
        let thumb_alpha = if bar_resp.hovered() || bar_resp.dragged() {
            115
        } else {
            64
        };
        let thumb_color = if theme.mode == rw_theme::Mode::Dark {
            Color32::from_white_alpha(thumb_alpha)
        } else {
            Color32::from_black_alpha(thumb_alpha)
        };
        painter.rect_filled(thumb, 3.0, thumb_color);
    }

    // トップレベル DragLayer へドラッグ中のサムネイルを共有する（ローカル領域でのクリップを回避）
    if drag.active {
        let preview = match display_items.get(drag.from_display) {
            Some(DisplayItem::Folder { name, .. }) => Some(widgets::DragPreview {
                source: Some(folders::folder_icon()),
                label: name.clone(),
                tint: Some(folders::folder_color(name)),
            }),
            Some(DisplayItem::Item { real_index, label, .. }) => {
                sprites.get(*real_index).map(|sprite| widgets::DragPreview {
                    source: thumbnails::source(state, &sprite.id, sprite.current_costume),
                    label: label.clone(),
                    tint: None,
                })
            }
            None => None,
        };
        if let Some(preview) = preview {
            widgets::set_drag_preview(ui.ctx(), preview);
        }
    } else {
        drag.from_display = 0;
    }
    ui.data_mut(|d| d.insert_temp(drag_id, drag));

    if let Some(MenuResult::Local(action)) = widgets::show_context_menu_ext(ui, menu_id, theme, rt)
    {
        folders_ui::handle_folder_menu_action(
            &action,
            FolderTargetKind::Sprite,
            None,
            selected.as_deref(),
            |sprite_id| {
                sprites
                    .iter()
                    .find(|s| s.id == sprite_id)
                    .map(|s| folders::split_name(&s.name).1.to_owned())
                    .unwrap_or_default()
            },
            state,
            &mut pane,
            rt,
        );
    }

    folders_ui::sync_current_folder(
        &mut pane,
        FolderTargetKind::Sprite,
        selected_folder.as_deref(),
        folders_enabled,
    );
    folders_ui::save_pane_state(ui, pane_id, pane);
}

fn show_search(ui: &mut Ui, list: Rect, id: egui::Id, theme: &Theme) -> (Rect, String) {
    let mut query = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let field = Rect::from_min_size(
        list.min,
        egui::vec2(list.width(), 27.0_f32.min(list.height())),
    );
    let input = Rect::from_min_max(
        field.min + egui::vec2(10.0, 3.0),
        field.right_bottom() - egui::vec2(20.0, 3.0),
    );
    ui.add(
        rw_theme::TextInput::unframed(
            &mut query,
            input,
            rw_theme::text::TextStyle::gui(13.333),
            theme.text_primary,
        )
        .id(id.with("input"))
        .hint_text(rw_i18n::addon_msg_or(
            "search-sprites/placeholder",
            "Search sprites...",
        )),
    );
    if !query.is_empty() {
        let clear =
            Rect::from_min_max(field.right_top() - egui::vec2(20.0, 0.0), field.right_bottom());
        if ui
            .interact(clear, id.with("clear"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            query.clear();
        }
        widgets::draw_text(
            ui.painter(),
            clear.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            25.0,
            theme.text_primary,
            false,
        );
    }
    ui.painter().hline(
        field.x_range(),
        field.bottom() - 0.5,
        Stroke::new(1.0, theme.ui_black_transparent),
    );
    let matching = query.to_lowercase();
    ui.data_mut(|data| data.insert_temp(id, query));
    (Rect::from_min_max(field.left_bottom(), list.max), matching)
}

fn index_at(
    pos: Pos2,
    list_rect: Rect,
    scroll: f32,
    tile_w: f32,
    columns: usize,
    count: usize,
) -> usize {
    if count == 0 || columns == 0 {
        return 0;
    }
    let step_x = tile_w + MARGIN * 2.0;
    let local_x = if rw_i18n::is_rtl() {
        (list_rect.right() - MARGIN - pos.x).max(0.0)
    } else {
        (pos.x - list_rect.left() - MARGIN).max(0.0)
    };
    let local_y = (pos.y - list_rect.top() - MARGIN + scroll).max(0.0);
    let col = (local_x / step_x) as usize;
    let row = (local_y / ROW_HEIGHT) as usize;
    let index = row * columns + col.min(columns - 1);
    index.min(count - 1)
}
