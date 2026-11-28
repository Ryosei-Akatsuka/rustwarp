//! TurboWarp's local Backpack. The browser host owns IndexedDB and Scratch VM assets.

mod platform;

use std::collections::HashSet;

use egui::{
    Align, Align2, Color32, Context, CornerRadius, DragAndDrop, Id, ImageSource, PointerButton,
    Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use rw_addons::SettingsStore;
use rw_i18n::t;
use rw_theme::{
    TextInput, Theme,
    text::{self, TextStyle},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::target_pane::ContextMenuItem;
use crate::target_pane::selector_item::{self, ItemOptions};
use crate::target_pane::widgets;

const HEADER_MARGIN: f32 = 8.0;
const ROW_HEIGHT: f32 = 88.0;
const PAGE_SIZE: usize = 20;
const TILE: Vec2 = vec2(64.0, 72.0);
const MARGIN: f32 = 4.0;
const FONT_SIZE: f32 = 13.6;

fn header_height(ctx: &Context) -> f32 {
    let label = t("gui.backpack.header", "Backpack");
    let text_h = text::measure(ctx, &label, TextStyle::gui(FONT_SIZE)).y.ceil();
    // 4px top + 4px bottom padding + 2px top/bottom border = 10px
    (text_h + 10.0).max(26.0)
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Costume,
    Sound,
    Script,
    Sprite,
}

impl Kind {
    fn label(self) -> String {
        match self {
            Self::Costume => t("gui.backpack.costumeLabel", "costume"),
            Self::Sound => t("gui.backpack.soundLabel", "sound"),
            Self::Script => t("gui.backpack.scriptLabel", "script"),
            Self::Sprite => t("gui.backpack.spriteLabel", "sprite"),
        }
    }
}

#[derive(Clone, Deserialize)]
struct Item {
    id: u64,
    name: String,
    kind: Kind,
    #[serde(deserialize_with = "thumbnail")]
    thumbnail: egui::load::Bytes,
}

fn thumbnail<'de, D: serde::Deserializer<'de>>(input: D) -> Result<egui::load::Bytes, D::Error> {
    Vec::<u8>::deserialize(input).map(|bytes| egui::load::Bytes::Shared(bytes.into()))
}

#[derive(Clone, Default, Deserialize)]
struct Contents {
    items: Vec<Item>,
    more: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssetSource {
    pub(crate) kind: Kind,
    pub(crate) target: String,
    pub(crate) index: usize,
    pub(crate) asset_id: String,
}

#[derive(Clone)]
struct SpriteSource(String);

#[derive(Clone)]
struct SpriteFolderSource {
    name: String,
    sprite_ids: Vec<String>,
}

fn folder_confirm_id() -> Id {
    Id::unique("rw-backpack-folder-confirm")
}

#[derive(Clone)]
struct DraggedItem {
    id: u64,
    kind: Kind,
}

#[derive(Clone)]
struct Command {
    method: &'static str,
    args: Value,
}

fn reply_id() -> Id {
    Id::unique("rw-backpack-reply")
}

fn drop_area_id() -> Id {
    Id::unique("rw-backpack-drop-area")
}

fn commands_id() -> Id {
    Id::unique("rw-backpack-commands")
}

fn context_menu_id() -> Id {
    Id::unique("rw-backpack-context-menu")
}

fn forget_contents_images(ctx: &Context, contents: &Contents) {
    for item in &contents.items {
        ctx.forget_image(&format!("bytes://backpack/{}.png", item.id));
    }
}

fn enqueue(ctx: &Context, method: &'static str, args: Value) {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<Command>>(commands_id())
            .push(Command { method, args });
    });
    ctx.request_repaint();
}

pub(crate) fn drag_asset(ctx: &Context, kind: Kind, target: &str, index: usize, asset_id: &str) {
    DragAndDrop::set_payload(
        ctx,
        AssetSource {
            kind,
            target: target.to_owned(),
            index,
            asset_id: asset_id.to_owned(),
        },
    );
}

pub(crate) fn drag_sprite(ctx: &Context, target: &str) {
    DragAndDrop::set_payload(ctx, SpriteSource(target.to_owned()));
}

pub(crate) fn drag_sprite_folder(ctx: &Context, name: &str, sprite_ids: Vec<String>) {
    DragAndDrop::set_payload(
        ctx,
        SpriteFolderSource {
            name: name.to_owned(),
            sprite_ids,
        },
    );
}

pub(crate) fn take_pending_folder_save(ctx: &Context) -> Option<(String, Vec<String>)> {
    ctx.data_mut(|data| {
        let pending = data.get_temp::<(String, Vec<String>)>(folder_confirm_id());
        if pending.is_some() {
            data.remove::<(String, Vec<String>)>(folder_confirm_id());
        }
        pending
    })
}

pub(crate) fn save_sprites(ctx: &Context, sprite_ids: &[String]) {
    for id in sprite_ids {
        enqueue(ctx, "save", json!({ "kind": Kind::Sprite, "target": id }));
    }
}

pub(crate) fn is_drop_area(ctx: &Context, pointer: Pos2) -> bool {
    ctx.data(|data| data.get_temp::<Rect>(drop_area_id()))
        .is_some_and(|area| area.contains(pointer))
}

/// Restore a dragged item onto a compatible editor pane or sprite tile.
pub fn accept(
    ctx: &Context,
    rect: Rect,
    target: Option<&str>,
    allowed: &[Kind],
    position: Option<Pos2>,
) -> Option<Kind> {
    let hit = ctx.input(|input| {
        input.pointer.button_released(PointerButton::Primary)
            && input
                .pointer
                .interact_pos()
                .is_some_and(|point| rect.contains(point))
    });
    if !hit {
        return None;
    }
    let item = DragAndDrop::payload::<DraggedItem>(ctx)?;
    if !allowed.contains(&item.kind) || (item.kind != Kind::Sprite && target.is_none()) {
        return None;
    }
    DragAndDrop::clear_payload(ctx);
    widgets::clear_drag_preview(ctx);
    enqueue(
        ctx,
        "restore",
        json!({
            "id": item.id,
            "target": target,
            "position": position.map(|point| [point.x, point.y]),
        }),
    );
    Some(item.kind)
}

#[derive(Default)]
pub struct Backpack {
    expanded: bool,
    contents: Contents,
    pending: bool,
    limit: usize,
    refresh: bool,
    error: Option<String>,
    rename: Option<(u64, String)>,
}

impl Backpack {
    /// Reserve the strip below the editor before drawing its drag sources.
    pub fn layout(
        &self,
        ctx: &Context,
        panel: Rect,
        settings: &SettingsStore,
        visible: bool,
    ) -> Rect {
        let header_h = header_height(ctx);
        let height = if !visible {
            0.0
        } else if self.expanded {
            HEADER_MARGIN + header_h + ROW_HEIGHT * self.rows(settings)
        } else {
            HEADER_MARGIN + header_h
        };
        let strip = Rect::from_min_max(
            pos2(panel.left(), (panel.bottom() - height).max(panel.top())),
            panel.max,
        );
        ctx.data_mut(|data| {
            if visible && self.expanded {
                data.insert_temp(drop_area_id(), self.list_rect(ctx, strip));
            } else {
                data.remove::<Rect>(drop_area_id());
            }
        });
        strip
    }

    pub fn script_drop_zone(&self, ctx: &Context) -> Option<Rect> {
        ctx.data(|data| data.get_temp(drop_area_id()))
    }

    pub fn save_script(
        &self,
        ctx: &Context,
        target: &str,
        block: String,
        block_ids: Vec<String>,
        thumbnail: String,
    ) {
        enqueue(
            ctx,
            "save",
            json!({
                "kind": Kind::Script, "target": target, "block": block, "blockIds": block_ids, "thumbnail": thumbnail,
            }),
        );
    }

    fn list_rect(&self, ctx: &Context, strip: Rect) -> Rect {
        let header_h = header_height(ctx);
        Rect::from_min_max(
            pos2(
                strip.left(),
                (strip.top() + HEADER_MARGIN + header_h).min(strip.bottom()),
            ),
            strip.max,
        )
    }

    fn rows(&self, settings: &SettingsStore) -> f32 {
        if settings.enabled("expanded-backpack") {
            settings
                .number_setting("expanded-backpack", "rows")
                .clamp(1.0, 4.0) as f32
        } else {
            1.0
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        strip: Rect,
        theme: &Theme,
        settings: &SettingsStore,
        dragging_script: bool,
    ) {
        let ctx = ui.ctx().clone();
        let rtl = rw_i18n::is_rtl();
        if strip.is_positive() {
            let header_h = header_height(&ctx);
            let header = Rect::from_min_size(
                pos2(strip.left(), strip.top() + HEADER_MARGIN),
                vec2(strip.width(), header_h),
            );
            let response = ui
                .interact(header, Id::unique("rw-backpack-header"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let corners = CornerRadius {
                nw: if rtl { 8 } else { 0 },
                ne: if rtl { 0 } else { 8 },
                sw: 0,
                se: 0,
            };
            // Paint border-box fill first so the 1px translucent border composites over
            // `$ui-white` rather than the underlying workspace background (`$ui-primary`).
            ui.painter().rect_filled(header, corners, theme.ui_white);
            ui.painter().rect_stroke(
                header,
                corners,
                Stroke::new(1.0, theme.ui_black_transparent),
                StrokeKind::Inside,
            );
            draw_status(
                ui,
                header,
                &t("gui.backpack.header", "Backpack"),
                theme.text_primary,
            );
            let list = self.list_rect(&ctx, strip);
            if self.expanded && list.is_positive() {
                self.show_contents(ui, list, theme, settings, dragging_script);
            }
            if response.clicked() {
                self.expanded = !self.expanded;
                self.error = None;
                if self.expanded {
                    self.limit = PAGE_SIZE;
                    self.refresh = true;
                } else {
                    forget_contents_images(&ctx, &self.contents);
                    self.contents = Contents::default();
                }
                ctx.request_repaint();
            }
        }
        if let Some(action) = widgets::show_context_menu_local(ui, context_menu_id(), theme) {
            if let Some(id_str) = action.strip_prefix("rename:")
                && let Ok(id) = id_str.parse::<u64>()
                && let Some(item) = self.contents.items.iter().find(|item| item.id == id)
            {
                self.rename = Some((id, item.name.clone()));
            } else if let Some(id_str) = action.strip_prefix("delete:")
                && let Ok(id) = id_str.parse::<u64>()
            {
                ctx.forget_image(&format!("bytes://backpack/{id}.png"));
                enqueue(&ctx, "delete", json!({ "id": id }));
            }
        }
        self.rename_dialog(&ctx, theme);
        self.update(&ctx);
    }

    fn show_contents(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        theme: &Theme,
        settings: &SettingsStore,
        dragging_script: bool,
    ) {
        let ctx = ui.ctx().clone();
        let rtl = rw_i18n::is_rtl();
        let border_x = if rtl {
            rect.left() + 0.5
        } else {
            rect.right() - 0.5
        };
        ui.painter().line_segment(
            [pos2(border_x, rect.top()), pos2(border_x, rect.bottom())],
            Stroke::new(1.0, theme.ui_black_transparent),
        );

        let asset = DragAndDrop::payload::<AssetSource>(&ctx);
        let sprite = DragAndDrop::payload::<SpriteSource>(&ctx);
        let folder = DragAndDrop::payload::<SpriteFolderSource>(&ctx);
        let (over, released) = ctx.input(|input| {
            (
                input
                    .pointer
                    .interact_pos()
                    .is_some_and(|point| rect.contains(point)),
                input.pointer.button_released(PointerButton::Primary),
            )
        });
        if over && released {
            if let Some(asset) = &asset {
                enqueue(&ctx, "save", json!(asset.as_ref()));
                DragAndDrop::clear_payload(&ctx);
                widgets::clear_drag_preview(&ctx);
            }
            if let Some(sprite) = &sprite {
                enqueue(
                    &ctx,
                    "save",
                    json!({ "kind": Kind::Sprite, "target": sprite.0 }),
                );
                DragAndDrop::clear_payload(&ctx);
                widgets::clear_drag_preview(&ctx);
            }
            if let Some(folder) = &folder {
                ctx.data_mut(|data| {
                    data.insert_temp(
                        folder_confirm_id(),
                        (folder.name.clone(), folder.sprite_ids.clone()),
                    );
                });
                DragAndDrop::clear_payload(&ctx);
                widgets::clear_drag_preview(&ctx);
            }
        }

        if let Some(error) = &self.error {
            let title = t("gui.backpack.errorBackpack", "Error loading backpack");
            draw_status(ui, rect, &format!("{title}\n{error}"), theme.text_primary);
        } else if self.pending && self.contents.items.is_empty() {
            draw_status(
                ui,
                rect,
                &t("gui.backpack.loadingBackpack", "Loading..."),
                theme.text_primary,
            );
        } else if self.contents.items.is_empty() {
            draw_status(
                ui,
                rect,
                &t("gui.backpack.emptyBackpack", "Backpack is empty"),
                theme.text_primary,
            );
        } else {
            self.tiles(ui, rect, theme, settings);
        }
        if over && (asset.is_some() || sprite.is_some() || folder.is_some() || dragging_script) {
            ui.painter()
                .rect_filled(rect, 0, theme.drop_highlight.gamma_multiply(0.75));
        }
    }

    fn tiles(&mut self, ui: &mut Ui, rect: Rect, theme: &Theme, settings: &SettingsStore) {
        let grid = settings.enabled("expanded-backpack");
        let enlarge = grid && settings.bool_setting("expanded-backpack", "upscale");
        let rtl = rw_i18n::is_rtl();
        let menu_id = context_menu_id();
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("rw-backpack-items")
                .max_rect(rect)
                .layout(egui::Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let scroll = if grid {
            ScrollArea::vertical()
        } else {
            ScrollArea::horizontal()
        };
        scroll
            .id_salt("rw-backpack-scroll")
            .max_height(rect.height())
            .max_width(rect.width())
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_min_width(rect.width());
                let columns = ((rect.width() - 1.0) / (TILE.x + MARGIN * 2.0))
                    .floor()
                    .max(1.0) as usize;
                let per_row = if grid { columns } else { usize::MAX };
                let row_layout = if rtl {
                    egui::Layout::right_to_left(Align::Center)
                } else {
                    egui::Layout::left_to_right(Align::Center)
                };
                for row in self.contents.items.chunks(per_row) {
                    ui.with_layout(row_layout, |ui| {
                        ui.set_min_width(rect.width());
                        for item in row {
                            let (cell, _) = ui.allocate_exact_size(
                                TILE + vec2(
                                    MARGIN * 2.0,
                                    if grid {
                                        MARGIN * 2.0
                                    } else {
                                        ROW_HEIGHT - TILE.y
                                    },
                                ),
                                Sense::hover(),
                            );
                            let tile = Rect::from_center_size(cell.center(), TILE);
                            let painter = ui.painter_at(tile);
                            painter.rect_filled(tile, 8, theme.ui_primary);
                            let thumb_source = ImageSource::Bytes {
                                uri: format!("bytes://backpack/{}.png", item.id).into(),
                                bytes: item.thumbnail.clone(),
                            };
                            let options = ItemOptions {
                                name: &item.kind.label(),
                                details: Some(&item.name),
                                number: None,
                                selected: false,
                                show_delete: false,
                                thumbnail: Some(thumb_source.clone()),
                                placeholder: None,
                                background_tint: None,
                                collage: None,
                                hover_fill: Some(theme.ui_primary),
                            };
                            let response = selector_item::draw_with_thumbnail_limit(
                                ui,
                                &painter,
                                tile,
                                Id::unique(("rw-backpack-item", item.id)),
                                &options,
                                theme,
                                if enlarge { None } else { Some(32.0) },
                            )
                            .response;
                            if response.drag_started() {
                                DragAndDrop::set_payload(
                                    ui.ctx(),
                                    DraggedItem {
                                        id: item.id,
                                        kind: item.kind,
                                    },
                                );
                                widgets::set_drag_preview(
                                    ui.ctx(),
                                    widgets::DragPreview {
                                        source: Some(thumb_source.clone()),
                                        label: item.name.clone(),
                                        tint: None,
                                    },
                                );
                            }
                            if response.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                widgets::set_drag_preview(
                                    ui.ctx(),
                                    widgets::DragPreview {
                                        source: Some(thumb_source),
                                        label: item.name.clone(),
                                        tint: None,
                                    },
                                );
                            }
                            if response.drag_stopped() {
                                widgets::clear_drag_preview(ui.ctx());
                            }
                            if response.secondary_clicked()
                                && let Some(pos) = ui.ctx().pointer_interact_pos()
                            {
                                let mut items = Vec::new();
                                if item.kind != Kind::Sprite {
                                    items.push(ContextMenuItem::local(
                                        t("tw.spriteSelectorItem.rename", "rename"),
                                        false,
                                        format!("rename:{}", item.id),
                                    ));
                                }
                                items.push(ContextMenuItem::local_dangerous(
                                    t("gui.spriteSelectorItem.contextMenuDelete", "delete"),
                                    item.kind != Kind::Sprite,
                                    format!("delete:{}", item.id),
                                ));
                                widgets::open_context_menu(ui, menu_id, pos, items);
                            }
                        }
                        if self.contents.more
                            && row.last().map(|item| item.id)
                                == self.contents.items.last().map(|item| item.id)
                            && styled_more_button(ui, theme)
                        {
                            self.limit += PAGE_SIZE;
                            self.refresh = true;
                        }
                    });
                }
            });
    }

    fn rename_dialog(&mut self, ctx: &Context, theme: &Theme) {
        let Some((id, name)) = self.rename.as_mut() else {
            return;
        };
        let title = t("tw.backpack.rename", "New name:");
        let mut commit = false;
        let mut cancel = false;
        let item_id = *id;

        let screen = ctx.content_rect();
        let modal_w = 352.0_f32.min((screen.width() - 32.0).max(260.0));
        let header_h = 50.0;
        let padding_x = 36.0;
        let padding_y = 24.0;
        let body_h = padding_y + 19.0 + 12.0 + 48.0 + 24.0 + 42.0 + padding_y;
        let modal_h = header_h + body_h;
        let top = (screen.top() + 100.0).min((screen.bottom() - modal_h - 16.0).max(16.0));
        let modal_rect = Rect::from_min_size(
            pos2((screen.center().x - modal_w * 0.5).round(), top.round()),
            vec2(modal_w, modal_h),
        );

        let overlay_resp = egui::Area::new(Id::unique("rw-backpack-rename-overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, theme.ui_modal_overlay);
                resp
            })
            .inner;
        if overlay_resp.clicked() {
            cancel = true;
        }

        egui::Area::new(Id::unique("rw-backpack-rename"))
            .order(egui::Order::Foreground)
            .fixed_pos(modal_rect.min)
            .show(ctx, |ui| {
                // Outer 4px translucent white border matching `modal.css`.
                let outer = modal_rect.expand(4.0);
                ui.painter().rect_filled(
                    outer,
                    CornerRadius::same(12),
                    theme.ui_white_transparent,
                );
                let header_rect =
                    Rect::from_min_size(modal_rect.min, vec2(modal_rect.width(), header_h));
                let body_rect = Rect::from_min_max(
                    pos2(modal_rect.left(), header_rect.bottom()),
                    modal_rect.max,
                );
                ui.painter().rect_filled(
                    header_rect,
                    CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: 0,
                        se: 0,
                    },
                    theme.ui_modal_header_background,
                );
                ui.painter().rect_filled(
                    body_rect,
                    CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 8,
                        se: 8,
                    },
                    theme.ui_modal_background,
                );
                text::paint_aligned(
                    ui.painter(),
                    header_rect.center(),
                    Align2::CENTER_CENTER,
                    &title,
                    TextStyle::gui(16.0).bold(),
                    theme.ui_modal_header_foreground,
                );
                // Close button (×) on trailing header edge.
                let rtl = rw_i18n::is_rtl();
                let close_center = if rtl {
                    pos2(header_rect.left() + 24.0, header_rect.center().y)
                } else {
                    pos2(header_rect.right() - 24.0, header_rect.center().y)
                };
                let close_rect = Rect::from_center_size(close_center, vec2(28.0, 28.0));
                let close_resp = ui
                    .interact(
                        close_rect,
                        ui.scope_id().with("bp-rename-close"),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().circle_filled(
                    close_center,
                    14.0,
                    Color32::from_black_alpha(if close_resp.hovered() { 50 } else { 26 }),
                );
                text::paint_aligned(
                    ui.painter(),
                    close_center,
                    Align2::CENTER_CENTER,
                    "×",
                    TextStyle::gui(18.0).bold(),
                    theme.ui_modal_header_foreground,
                );
                if close_resp.clicked() {
                    cancel = true;
                }

                let content = Rect::from_min_size(
                    pos2(body_rect.left() + padding_x, body_rect.top() + padding_y),
                    vec2(body_rect.width() - padding_x * 2.0, body_rect.height() - padding_y),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                    ui.set_width(content.width());
                    let label_h = 19.0;
                    text::paint_aligned(
                        ui.painter(),
                        content.min,
                        Align2::LEFT_TOP,
                        &title,
                        TextStyle::gui(16.0).weight(text::Weight::Medium),
                        theme.text_primary,
                    );
                    let mut y = content.top() + label_h + 12.0;

                    let input_rect =
                        Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 48.0));
                    let input_id = ui.scope_id().with(("backpack-rename-input", item_id));
                    let first_frame = !ui
                        .ctx()
                        .data_mut(|data| data.get_temp::<bool>(input_id).unwrap_or(false));
                    let focused = first_frame || ui.memory(|memory| memory.has_focus(input_id));
                    ui.painter().rect(
                        input_rect,
                        CornerRadius::same(5),
                        theme.input_background,
                        if focused {
                            Stroke::new(2.0, Color32::from_rgb(0, 95, 204))
                        } else {
                            Stroke::new(1.0, theme.ui_black_transparent)
                        },
                        StrokeKind::Inside,
                    );
                    let response = ui.add(
                        TextInput::unframed(
                            name,
                            input_rect.shrink2(vec2(16.0, 0.0)),
                            TextStyle::gui(14.0),
                            theme.text_primary,
                        )
                        .id(input_id),
                    );
                    if first_frame {
                        ui.ctx().data_mut(|data| data.insert_temp(input_id, true));
                        response.request_focus();
                        if let Some(mut edit) = egui::TextEdit::load_state(ui.ctx(), input_id) {
                            edit.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(name.chars().count()),
                            )));
                            egui::TextEdit::store_state(ui.ctx(), input_id, edit);
                        }
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    y += 48.0 + 24.0;

                    let ok_label = t("gui.prompt.ok", "OK");
                    let cancel_label = t("gui.prompt.cancel", "Cancel");
                    let button_style = TextStyle::gui(13.6).weight(text::Weight::SemiBold);
                    let ok_width = text::measure(ui.ctx(), &ok_label, button_style).x + 32.0;
                    let cancel_width = text::measure(ui.ctx(), &cancel_label, button_style).x + 34.0;
                    let button_y = content.top().max(y) + 1.0;
                    let ok_rect = Rect::from_min_size(
                        pos2(content.right() - ok_width, button_y),
                        vec2(ok_width, 40.0),
                    );
                    let cancel_rect = Rect::from_min_size(
                        pos2(ok_rect.left() - 8.0 - cancel_width, button_y - 1.0),
                        vec2(cancel_width, 42.0),
                    );
                    let ok_resp = ui
                        .interact(ok_rect, ui.scope_id().with("bp-rename-ok"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter()
                        .rect_filled(ok_rect, CornerRadius::same(4), theme.looks_secondary);
                    text::paint_aligned(
                        ui.painter(),
                        ok_rect.center(),
                        Align2::CENTER_CENTER,
                        &ok_label,
                        button_style,
                        Color32::WHITE,
                    );
                    let cancel_resp = ui
                        .interact(
                            cancel_rect,
                            ui.scope_id().with("bp-rename-cancel"),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect(
                        cancel_rect,
                        CornerRadius::same(4),
                        Color32::WHITE,
                        Stroke::new(1.0, theme.ui_black_transparent),
                        StrokeKind::Inside,
                    );
                    text::paint_aligned(
                        ui.painter(),
                        cancel_rect.center(),
                        Align2::CENTER_CENTER,
                        &cancel_label,
                        button_style,
                        Color32::BLACK,
                    );
                    if ok_resp.clicked() {
                        commit = true;
                    }
                    if cancel_resp.clicked() {
                        cancel = true;
                    }
                    let used_height = (button_y + 41.0 + padding_y - content.top()).max(0.0);
                    ui.allocate_rect(
                        Rect::from_min_size(content.min, vec2(content.width(), used_height)),
                        Sense::hover(),
                    );
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if commit && !name.is_empty() {
            enqueue(ctx, "rename", json!({ "id": item_id, "name": name }));
        }
        if commit || cancel {
            self.rename = None;
        }
    }

    fn update(&mut self, ctx: &Context) {
        if let Some(reply) = ctx.data_mut(|data| {
            data.remove_temp::<Option<Result<Option<Contents>, String>>>(reply_id())
                .flatten()
        }) {
            self.pending = false;
            match reply {
                Ok(Some(contents)) if self.expanded => {
                    let next_ids: HashSet<u64> = contents.items.iter().map(|i| i.id).collect();
                    for old in &self.contents.items {
                        if !next_ids.contains(&old.id) {
                            ctx.forget_image(&format!("bytes://backpack/{}.png", old.id));
                        }
                    }
                    self.contents = contents;
                }
                Ok(_) => {}
                Err(message) => self.error = Some(message),
            }
        }
        if self.pending {
            return;
        }
        let commands = ctx.data_mut(|data| {
            data.remove_temp::<Vec<Command>>(commands_id())
                .unwrap_or_default()
        });
        if commands.is_empty() && !self.refresh {
            return;
        }
        let needs_list = self.refresh || commands.iter().any(|command| command.method != "restore");
        self.error = None;
        self.pending = true;
        self.refresh = false;
        platform::dispatch(
            ctx,
            commands,
            (self.expanded && needs_list).then_some(self.limit.max(PAGE_SIZE)),
        );
        ctx.request_repaint();
    }
}

fn styled_more_button(ui: &mut Ui, theme: &Theme) -> bool {
    let label = t("gui.backpack.more", "More");
    let style = TextStyle::gui(FONT_SIZE).bold();
    let text_size = text::measure(ui.ctx(), &label, style);
    let btn_size = text_size + vec2(16.0, 16.0);
    let (outer, _) = ui.allocate_exact_size(btn_size + vec2(16.0, 16.0), Sense::hover());
    let btn_rect = Rect::from_center_size(outer.center(), btn_size);
    let response = ui
        .interact(btn_rect, Id::unique("rw-backpack-more"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter()
        .rect_filled(btn_rect, CornerRadius::same(8), theme.looks_secondary);
    text::paint_aligned(
        ui.painter(),
        btn_rect.center(),
        Align2::CENTER_CENTER,
        &label,
        style,
        Color32::WHITE,
    );
    response.clicked()
}

fn draw_status(ui: &Ui, rect: Rect, label: &str, color: Color32) {
    text::paint_aligned(
        ui.painter(),
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        TextStyle::gui(FONT_SIZE),
        color,
    );
}
