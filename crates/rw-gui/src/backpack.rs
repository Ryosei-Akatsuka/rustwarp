//! TurboWarp's local Backpack. The browser host owns IndexedDB and Scratch VM assets.

mod platform;

use egui::{
    Align, Align2, Color32, Context, CornerRadius, DragAndDrop, Id, ImageSource,
    PointerButton, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use rw_addons::SettingsStore;
use rw_i18n::t;
use rw_theme::{
    Theme,
    text::{self, TextStyle},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::target_pane::selector_item::{self, ItemOptions};

const HEADER_HEIGHT: f32 = 26.0;
const HEADER_MARGIN: f32 = 8.0;
const ROW_HEIGHT: f32 = 88.0;
const PAGE_SIZE: usize = 20;
const TILE: Vec2 = vec2(64.0, 72.0);
const MARGIN: f32 = 4.0;
const FONT_SIZE: f32 = 13.6;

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
struct AssetSource {
    kind: Kind,
    target: String,
    index: usize,
    asset_id: String,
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
        let height = if !visible {
            0.0
        } else if self.expanded {
            HEADER_MARGIN + HEADER_HEIGHT + ROW_HEIGHT * self.rows(settings)
        } else {
            HEADER_MARGIN + HEADER_HEIGHT
        };
        let strip = Rect::from_min_max(
            pos2(panel.left(), (panel.bottom() - height).max(panel.top())),
            panel.max,
        );
        ctx.data_mut(|data| {
            if visible && self.expanded {
                data.insert_temp(drop_area_id(), self.list_rect(strip));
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

    fn list_rect(&self, strip: Rect) -> Rect {
        Rect::from_min_max(
            pos2(
                strip.left(),
                (strip.top() + HEADER_MARGIN + HEADER_HEIGHT).min(strip.bottom()),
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
        if strip.is_positive() {
            let header = Rect::from_min_size(
                pos2(strip.left(), strip.top() + HEADER_MARGIN),
                vec2(strip.width(), HEADER_HEIGHT),
            );
            let response = ui
                .interact(header, Id::unique("rw-backpack-header"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect(
                header,
                CornerRadius {
                    ne: 8,
                    ..CornerRadius::ZERO
                },
                theme.ui_white,
                Stroke::new(1.0, theme.ui_black_transparent),
                StrokeKind::Inside,
            );
            draw_status(
                ui,
                header,
                &t("gui.backpack.header", "Backpack"),
                theme.text_primary,
            );
            if self.expanded && self.list_rect(strip).is_positive() {
                self.show_contents(ui, self.list_rect(strip), theme, settings, dragging_script);
            }
            if response.clicked() {
                self.expanded = !self.expanded;
                self.error = None;
                if self.expanded {
                    self.limit = PAGE_SIZE;
                    self.refresh = true;
                } else {
                    self.contents = Contents::default();
                }
                ctx.request_repaint();
            }
        }
        self.rename_dialog(&ctx);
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
        ui.painter().line_segment(
            [
                rect.right_top() - vec2(0.5, 0.0),
                rect.right_bottom() - vec2(0.5, 0.0),
            ],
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
            }
            if let Some(sprite) = &sprite {
                enqueue(
                    &ctx,
                    "save",
                    json!({ "kind": Kind::Sprite, "target": sprite.0 }),
                );
                DragAndDrop::clear_payload(&ctx);
            }
            if let Some(folder) = &folder {
                ctx.data_mut(|data| {
                    data.insert_temp(
                        folder_confirm_id(),
                        (folder.name.clone(), folder.sprite_ids.clone()),
                    );
                });
                DragAndDrop::clear_payload(&ctx);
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
                let columns = ((rect.width() - 1.0) / (TILE.x + MARGIN * 2.0))
                    .floor()
                    .max(1.0) as usize;
                let per_row = if grid { columns } else { usize::MAX };
                for row in self.contents.items.chunks(per_row) {
                    ui.horizontal(|ui| {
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
                            let options = ItemOptions {
                                name: &item.kind.label(),
                                details: Some(&item.name),
                                number: None,
                                selected: false,
                                show_delete: false,
                                thumbnail: Some(ImageSource::Bytes {
                                    uri: format!("bytes://backpack/{}.png", item.id).into(),
                                    bytes: item.thumbnail.clone(),
                                }),
                                placeholder: None,
                                background_tint: None,
                                collage: None,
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
                            }
                            if response.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            response.context_menu(|ui| {
                                if item.kind != Kind::Sprite
                                    && ui
                                        .button(t(
                                            "gui.spriteSelectorItem.contextMenuRename",
                                            "rename",
                                        ))
                                        .clicked()
                                {
                                    self.rename = Some((item.id, item.name.clone()));
                                    ui.close();
                                }
                                if ui
                                    .button(t("gui.spriteSelectorItem.contextMenuDelete", "delete"))
                                    .clicked()
                                {
                                    enqueue(ui.ctx(), "delete", json!({ "id": item.id }));
                                    ui.close();
                                }
                            });
                        }
                        if self.contents.more
                            && row.last().map(|item| item.id)
                                == self.contents.items.last().map(|item| item.id)
                            && ui.button(t("gui.backpack.more", "More")).clicked()
                        {
                            self.limit += PAGE_SIZE;
                            self.refresh = true;
                        }
                    });
                }
            });
    }

    fn rename_dialog(&mut self, ctx: &Context) {
        let Some((id, name)) = self.rename.as_mut() else {
            return;
        };
        let mut commit = false;
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("rw-backpack-rename")).show(ctx, |ui| {
            ui.label(t("tw.backpack.rename", "New name:"));
            let edit = ui.text_edit_singleline(name);
            if !ui.memory(|memory| memory.had_focus_last_frame(edit.id)) {
                edit.request_focus();
            }
            ui.horizontal(|ui| {
                cancel = ui.button(t("gui.prompt.cancel", "Cancel")).clicked();
                commit = ui.button(t("gui.prompt.ok", "OK")).clicked()
                    || ui.input(|input| input.key_pressed(egui::Key::Enter));
            });
        });
        if commit && !name.is_empty() {
            enqueue(ctx, "rename", json!({ "id": id, "name": name }));
        }
        if commit || cancel || modal.should_close() {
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
                Ok(Some(contents)) if self.expanded => self.contents = contents,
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
