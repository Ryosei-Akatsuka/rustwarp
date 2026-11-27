//! `components/library/` + `components/library-item/` + `components/tag-button/` の再現。
//!
//! グリッド・検索・タグ・お気に入り・ホバーでのコスチューム切り替え・サウンドの再生ボタン
//! までを 1 つのフルスクリーンモーダルとして描く。

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, LibraryKind, LibraryUiState, ModalKind, VariableScope};
use rw_theme::{
    TextInput, Theme,
    text::{self, Overflow, TextStyle},
};

use super::data::{self, Item};
use super::extension_gallery::{self, GalleryStatus};
use super::frame::{self, Palette, SPACE};

const ITEM_SIZE: f32 = 160.0;
const FEATURED_WIDTH: f32 = 300.0;
const FILTER_BAR_HEIGHT: f32 = 72.0;
const FILTER_HEIGHT: f32 = 40.0;
const TAG_HEIGHT: f32 = 40.0;
const SOUND_PRIMARY: Color32 = Color32::from_rgb(0xCF, 0x63, 0xCF);

#[derive(Clone, Debug)]
enum Action {
    Select(usize),
    Favorite(usize),
    Play(usize),
    Stop,
    OpenUrl(String),
}

struct Cell {
    kind: CellKind,
    outer: Rect,
}

enum CellKind {
    Item {
        data_index: usize,
        favorite_copy: bool,
    },
    Separator,
}

/// ライブラリモーダルを 1 フレーム描く。
pub fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    kind: LibraryKind,
) {
    // 初回フレームで localStorage からお気に入りを読み込む（pixeltest 時は空のまま）。
    if state.modals.library.frames_waited == 0
        && !crate::is_pixel_state(ctx, "library-sprite")
        && !crate::is_pixel_state(ctx, "library-costume")
        && !crate::is_pixel_state(ctx, "library-backdrop")
        && !crate::is_pixel_state(ctx, "library-sound")
        && !crate::is_pixel_state(ctx, "library-extension")
        && let Some(stored) = extension_gallery::load_favorites(kind)
    {
        state.modals.library.favorites = stored.clone();
        state.modals.library.initial_favorites = stored.clone();
        state
            .modals
            .library_favorites_by_kind
            .insert(kind, stored);
    }

    // 拡張機能ライブラリはギャラリーメタデータをフェッチしつつ組み立てる。
    let mut extension_items: Vec<Item> = Vec::new();
    let mut gallery_waiting = false;
    let items: &[Item] = if kind == LibraryKind::Extension {
        if crate::is_pixel_state(ctx, "library-extension") {
            extension_items = data::extensions();
        } else {
            match extension_gallery::poll_gallery(ctx) {
                GalleryStatus::Waiting => {
                    gallery_waiting = true;
                }
                GalleryStatus::TimedOutLoading => {
                    extension_items = data::builtin_extensions();
                    extension_items.push(Item::separator_item());
                    extension_items.push(data::gallery_loading_item());
                }
                GalleryStatus::Loaded(gallery) => {
                    let locale = rw_i18n::locale_code();
                    extension_items = data::builtin_extensions();
                    extension_items.push(Item::separator_item());
                    extension_items.push(data::gallery_more_item());
                    extension_items.extend(gallery.iter().map(|ext| ext.to_item(locale)));
                }
                GalleryStatus::Error => {
                    extension_items = data::builtin_extensions();
                    extension_items.push(Item::separator_item());
                    extension_items.push(data::gallery_error_item());
                }
            }
        }
        extension_items.as_slice()
    } else {
        match kind {
            LibraryKind::Sprite => data::sprites(),
            LibraryKind::Costume => data::costumes(),
            LibraryKind::Backdrop => data::backdrops(),
            LibraryKind::Sound => data::sounds(),
            LibraryKind::Extension => &[],
        }
    };

    // 互換性の確認ダイアログの結果を先に処理する。
    if let Some(outcome) = state.modals.take_confirm_result() {
        if outcome.confirmed {
            if let Some(index) = state.modals.pending_library_select.take()
                && let Some(item) = items.get(index)
            {
                let item = item.clone();
                // Confirm はダイアログ側で閉じている。select がライブラリを閉じる。
                select(state, rt, theme, kind, &item);
                return;
            }
        } else {
            state.modals.pending_library_select = None;
        }
    }

    let title = title_for(kind);
    let tags = tags_for(kind);
    let spec = frame::ModalSpec::new(title).fullscreen();
    let pal = frame::palette(theme);

    let mut action: Option<Action> = None;

    let frame = {
        let lib = &mut state.modals.library;
        lib.frames_waited = lib.frames_waited.saturating_add(1);
        if lib.frames_waited >= 1 {
            lib.can_display = true;
        }

        frame::modal(ctx, theme, "library-modal", &spec, |ui, body| {
            filter_bar(ui, body, tags, lib, &pal, &mut action);
            if lib.can_display && !gallery_waiting {
                grid(ui, body, items, kind, lib, &pal, &mut action);
            } else {
                let grid_rect = Rect::from_min_max(
                    pos2(body.left(), body.top() + FILTER_BAR_HEIGHT),
                    body.max,
                );
                super::paint_spinner(
                    ui.painter(),
                    grid_rect.center(),
                    40.0,
                    pal.ui_white_transparent,
                    pal.looks_secondary,
                );
            }
        })
    };

    if frame.close {
        if state.modals.library.playing.is_some() {
            rt.send(Command::Raw {
                method: "stopSoundPreview".into(),
                args_json: "[]".into(),
            });
        }
        if kind == LibraryKind::Extension {
            extension_gallery::on_extension_library_closed();
        }
        state.modals.close();
        return;
    }

    match action {
        Some(Action::Select(index)) => {
            if let Some(item) = items.get(index) {
                let item = item.clone();
                if item.incompatible_with_scratch
                    && !is_favorite(&state.modals.library, &item)
                    && !ctx.input(|i| i.modifiers.shift)
                {
                    state.modals.pending_library_select = Some(index);
                    state.modals.request_confirm(rw_core::ConfirmRequest {
                        id: 0,
                        title: rw_i18n::t("tw.confirmIncompatibleExtension", "Are you sure?"),
                        message: rw_i18n::t(
                            "tw.confirmIncompatibleExtension",
                            "This extension is incompatible with Scratch. Projects made with it cannot be uploaded to the Scratch website. Are you sure you want to enable it?",
                        ),
                        confirm_label: rw_i18n::t("gui.prompt.ok", "OK"),
                        danger: true,
                    });
                } else {
                    select(state, rt, theme, kind, &item);
                }
            }
        }
        Some(Action::Favorite(index)) => {
            if let Some(item) = items.get(index) {
                toggle_favorite(&mut state.modals.library, item);
                state
                    .modals
                    .library_favorites_by_kind
                    .insert(kind, state.modals.library.favorites.clone());
                extension_gallery::save_favorites(kind, &state.modals.library.favorites);
            }
        }
        Some(Action::Play(index)) => {
            if let Some(sound) = items.get(index).and_then(|item| item.sound.as_ref()) {
                rt.send(Command::Raw {
                    method: "playSoundPreview".into(),
                    args_json: serde_json::json!([sound.md5ext]).to_string(),
                });
                state.modals.library.playing = Some(index);
            }
        }
        Some(Action::Stop) => {
            rt.send(Command::Raw {
                method: "stopSoundPreview".into(),
                args_json: "[]".into(),
            });
            state.modals.library.playing = None;
        }
        Some(Action::OpenUrl(url)) => {
            open_url(rt, &url);
        }
        None => {}
    }
}

/// `icon--filter.svg` の形（円 + 斜めの持ち手）を任意の色で描く。
fn draw_filter_icon(ui: &Ui, rect: Rect, color: Color32) {
    let scale = rect.width() / 14.5;
    let cx = rect.left() + 5.5 * scale;
    let cy = rect.top() + 5.5 * scale;
    let radius = 5.0 * scale;
    let stroke = Stroke::new(2.0 * scale, color);
    let segments = 20;
    let mut points = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let angle = std::f32::consts::TAU * i as f32 / segments as f32;
        points.push(pos2(cx + radius * angle.cos(), cy + radius * angle.sin()));
    }
    ui.painter().add(egui::Shape::line(points, stroke));
    ui.painter().line_segment(
        [
            pos2(rect.left() + 9.2 * scale, rect.top() + 9.2 * scale),
            pos2(rect.right(), rect.bottom()),
        ],
        stroke,
    );
}

fn title_for(kind: LibraryKind) -> String {
    match kind {
        LibraryKind::Sprite => rw_i18n::t("gui.spriteLibrary.chooseASprite", "Choose a Sprite"),
        LibraryKind::Costume => rw_i18n::t("gui.costumeLibrary.chooseACostume", "Choose a Costume"),
        LibraryKind::Backdrop => {
            rw_i18n::t("gui.costumeLibrary.chooseABackdrop", "Choose a Backdrop")
        }
        LibraryKind::Sound => rw_i18n::t("gui.soundLibrary.chooseASound", "Choose a Sound"),
        LibraryKind::Extension => rw_i18n::t(
            "gui.extensionLibrary.chooseAnExtension",
            "Choose an Extension",
        ),
    }
}

fn tags_for(kind: LibraryKind) -> &'static [data::Tag] {
    match kind {
        LibraryKind::Sprite | LibraryKind::Costume => data::SPRITE_TAGS,
        LibraryKind::Backdrop => data::BACKDROP_TAGS,
        LibraryKind::Sound => data::SOUND_TAGS,
        LibraryKind::Extension => data::EXTENSION_TAGS,
    }
}

fn favorite_key(item: &Item) -> &str {
    item.extension_id.as_deref().unwrap_or(&item.name)
}

fn is_favorite(lib: &LibraryUiState, item: &Item) -> bool {
    lib.favorites.iter().any(|f| f == favorite_key(item))
}

fn is_initial_favorite(lib: &LibraryUiState, item: &Item) -> bool {
    lib.initial_favorites
        .iter()
        .any(|f| f == favorite_key(item))
}

fn toggle_favorite(lib: &mut LibraryUiState, item: &Item) {
    let key = favorite_key(item).to_string();
    if let Some(pos) = lib.favorites.iter().position(|f| *f == key) {
        lib.favorites.remove(pos);
    } else {
        lib.favorites.push(key);
    }
}

fn open_url(rt: &mut dyn Runtime, url: &str) {
    rt.send(Command::Raw {
        method: "openURL".into(),
        args_json: serde_json::to_string(&[url]).unwrap_or_default(),
    });
}

/// フィルタ後のセル一覧。`None` は区切り線。
fn cells(items: &[Item], lib: &LibraryUiState) -> Vec<Option<(usize, bool)>> {
    let mut result = Vec::new();
    let favorites_only_section = lib.selected_tag == "all" && lib.filter_query.is_empty();

    if favorites_only_section {
        let favorites: Vec<(usize, bool)> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.separator && is_initial_favorite(lib, item))
            .map(|(index, _)| (index, true))
            .collect();
        if !favorites.is_empty() {
            result.extend(favorites.into_iter().map(Some));
            result.push(None);
        }
        result.extend(items.iter().enumerate().map(|(index, item)| {
            if item.separator {
                None
            } else {
                Some((index, false))
            }
        }));
        return result;
    }

    let mut favorites = Vec::new();
    let mut others = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.separator || !item.has_tag(&lib.selected_tag) || !item.matches(&lib.filter_query) {
            continue;
        }
        if is_initial_favorite(lib, item) {
            favorites.push(Some((index, true)));
        } else {
            others.push(Some((index, false)));
        }
    }
    result.extend(favorites);
    result.extend(others);
    result
}

// ---------------------------------------------------------------------------
// フィルターバー
// ---------------------------------------------------------------------------

fn filter_bar(
    ui: &mut Ui,
    body: Rect,
    tags: &'static [data::Tag],
    lib: &mut LibraryUiState,
    pal: &Palette,
    action: &mut Option<Action>,
) {
    let rtl = rw_i18n::is_rtl();
    let bar = Rect::from_min_size(body.min, vec2(body.width(), FILTER_BAR_HEIGHT));
    ui.painter().rect_filled(bar, 0, pal.looks_transparent);

    let y = bar.center().y - FILTER_HEIGHT / 2.0;

    // 検索フィールド。フォーカス中か入力があると 11.5rem → 18.75rem に伸びる。
    let focused = ui.memory(|m| m.has_focus(egui::Id::unique("library-search")));
    let target_width = if focused || !lib.filter_query.is_empty() {
        300.0
    } else {
        184.0
    };
    let width = ui.ctx().animate_value_with_time(
        egui::Id::unique("library-search-width"),
        target_width,
        0.2,
    );
    let filter_rect = if rtl {
        Rect::from_min_size(pos2(bar.right() - 16.0 - width, y), vec2(width, FILTER_HEIGHT))
    } else {
        Rect::from_min_size(pos2(bar.left() + 16.0, y), vec2(width, FILTER_HEIGHT))
    };
    ui.painter()
        .rect_filled(filter_rect, FILTER_HEIGHT / 2.0, pal.ui_white);

    let icon_rect = if rtl {
        Rect::from_center_size(
            pos2(filter_rect.right() - 16.0 - 8.0, filter_rect.center().y),
            vec2(16.0, 16.0),
        )
    } else {
        Rect::from_center_size(
            pos2(filter_rect.left() + 16.0 + 8.0, filter_rect.center().y),
            vec2(16.0, 16.0),
        )
    };
    draw_filter_icon(ui, icon_rect, pal.looks_secondary);

    let input_rect = if rtl {
        Rect::from_min_max(
            pos2(filter_rect.left() + 32.0, filter_rect.top()),
            pos2(filter_rect.right() - 48.0, filter_rect.bottom()),
        )
    } else {
        Rect::from_min_max(
            pos2(filter_rect.left() + 48.0, filter_rect.top()),
            pos2(filter_rect.right() - 32.0, filter_rect.bottom()),
        )
    };
    let response = ui.add(
        TextInput::unframed(
            &mut lib.filter_query,
            input_rect,
            TextStyle::gui(12.0),
            pal.text_primary,
        )
        .id(egui::Id::unique("library-search"))
        .hint_text(rw_i18n::t("gui.library.filterPlaceholder", "Search")),
    );
    if response.changed() {
        lib.scroll_to_top = true;
        lib.selected_tag = "all".to_string();
    }

    if !lib.filter_query.is_empty() {
        let x_rect = if rtl {
            Rect::from_center_size(
                pos2(filter_rect.left() + 20.0, filter_rect.center().y),
                vec2(20.0, 20.0),
            )
        } else {
            Rect::from_center_size(
                pos2(filter_rect.right() - 20.0, filter_rect.center().y),
                vec2(20.0, 20.0),
            )
        };
        let resp = ui.interact(
            x_rect,
            ui.scope_id().with("library-search-clear"),
            Sense::click(),
        );
        let c = x_rect.center();
        let r = 3.5;
        let stroke = Stroke::new(2.0, pal.looks_secondary);
        ui.painter()
            .line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
        ui.painter()
            .line_segment([c + vec2(r, -r), c + vec2(-r, r)], stroke);
        if resp.clicked() {
            lib.filter_query.clear();
            lib.scroll_to_top = true;
        }
    }

    // 区切り線（`transform: scaleY(1.39)` で 55.6px）
    let divider_height = FILTER_HEIGHT * 1.39;
    let divider_x = if rtl {
        filter_rect.left() - 12.0
    } else {
        filter_rect.right() + 12.0
    };
    let mut dy = bar.center().y - divider_height / 2.0;
    while dy < bar.center().y + divider_height / 2.0 {
        ui.painter().line_segment(
            [pos2(divider_x, dy), pos2(divider_x, dy + 3.0)],
            Stroke::new(1.0, pal.ui_black_transparent),
        );
        dy += 6.0;
    }
    let mut x = if rtl {
        divider_x - 12.0
    } else {
        divider_x + 12.0
    };

    // タグボタン
    let font = TextStyle::gui(16.0);
    let all_tags = std::iter::once(&data::ALL_TAG).chain(tags.iter());
    for tag in all_tags {
        let label = if tag.tag == "tw" {
            rw_i18n::t(tag.id, "TurboWarp")
        } else {
            rw_i18n::t(tag.id, tag.default)
        };
        let galley = text::layout(ui.ctx(), &label, font, Overflow::Visible);
        let btn_w = galley.size.x + 32.0;
        let button = if rtl {
            let b = Rect::from_min_size(
                pos2(x - btn_w, bar.center().y - TAG_HEIGHT / 2.0),
                vec2(btn_w, TAG_HEIGHT),
            );
            if b.left() < bar.left() + 16.0 {
                break;
            }
            b
        } else {
            let b = Rect::from_min_size(
                pos2(x, bar.center().y - TAG_HEIGHT / 2.0),
                vec2(btn_w, TAG_HEIGHT),
            );
            if b.right() > bar.right() - 16.0 {
                break;
            }
            b
        };
        let active = lib.selected_tag.eq_ignore_ascii_case(tag.tag);
        let resp = ui.interact(
            button,
            ui.scope_id().with(("library-tag", tag.tag)),
            Sense::click(),
        );
        let fill = if active {
            pal.data_primary
        } else {
            pal.looks_secondary
        };
        ui.painter().rect_filled(button, TAG_HEIGHT / 2.0, fill);
        galley.paint(
            ui.painter(),
            button.center() - galley.size / 2.0,
            pal.ui_white,
        );
        if resp.clicked() {
            lib.selected_tag = tag.tag.to_string();
            lib.filter_query.clear();
            lib.scroll_to_top = true;
            lib.hovered = None;
            lib.playing = None;
            *action = Some(Action::Stop);
        }
        if rtl {
            x = button.left() - 12.0;
        } else {
            x = button.right() + 12.0;
        }
    }
}

// ---------------------------------------------------------------------------
// グリッド
// ---------------------------------------------------------------------------

fn grid(
    ui: &mut Ui,
    body: Rect,
    items: &[Item],
    kind: LibraryKind,
    lib: &mut LibraryUiState,
    pal: &Palette,
    action: &mut Option<Action>,
) {
    let grid_rect = Rect::from_min_max(pos2(body.left(), body.top() + FILTER_BAR_HEIGHT), body.max);
    let width = grid_rect.width();

    let cells = cells(items, lib);
    // まず高さを測ってから ScrollArea に流し込む。
    let placed = place_cells(ui, &cells, items, width);

    let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if lib.scroll_to_top {
        scroll = scroll.vertical_scroll_offset(0.0);
        lib.scroll_to_top = false;
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(grid_rect), |ui| {
        scroll.show(ui, |ui| {
            ui.set_min_width(width);
            let has_note =
                matches!(kind, LibraryKind::Sprite | LibraryKind::Costume) && !cells.is_empty();
            let note_height = if has_note { 44.0 } else { 0.0 };
            let (_, _) =
                ui.allocate_exact_size(vec2(width, placed.height + note_height), Sense::hover());
            let origin = ui.min_rect().min;
            let clip = ui.clip_rect();
            let time = ui.input(|i| i.time);
            let mut any_hovered = false;

            for cell in &placed.cells {
                let rect = cell.outer.translate(origin.to_vec2());
                if !clip.intersects(rect) {
                    continue;
                }
                match &cell.kind {
                    CellKind::Separator => {
                        let y = rect.center().y;
                        ui.painter().line_segment(
                            [pos2(rect.left(), y), pos2(rect.right(), y)],
                            Stroke::new(2.0, pal.ui_black_transparent),
                        );
                    }
                    CellKind::Item {
                        data_index,
                        favorite_copy,
                    } => {
                        let item = &items[*data_index];
                        if item.featured {
                            if featured_item(
                                ui,
                                rect,
                                item,
                                *data_index,
                                *favorite_copy,
                                lib,
                                pal,
                                action,
                            ) {
                                lib.hovered = Some(*data_index);
                                any_hovered = true;
                            }
                        } else if ordinary_item(
                            ui,
                            rect,
                            item,
                            *data_index,
                            *favorite_copy,
                            kind,
                            lib,
                            pal,
                            time,
                            action,
                        ) {
                            any_hovered = true;
                        }
                    }
                }
            }

            if !any_hovered {
                lib.hovered = None;
                lib.icon_index = 0;
            }

            // 商標の注意書き（スプライト / コスチューム）
            if has_note {
                let note_rect = Rect::from_min_size(
                    pos2(origin.x + 16.0, origin.y + placed.height + 8.0),
                    vec2(width - 32.0, 36.0),
                );
                frame::text_wrapped(
                    ui,
                    note_rect,
                    &data::removed_trademarks(),
                    16.0,
                    Color32::from_rgba_unmultiplied(87, 94, 117, 191),
                );
            }
        });
    });
}

struct Placed {
    cells: Vec<Cell>,
    height: f32,
}

fn place_cells(ui: &Ui, cells: &[Option<(usize, bool)>], items: &[Item], width: f32) -> Placed {
    let rtl = rw_i18n::is_rtl();
    let mut placed = Vec::new();
    let mut x = 8.0;
    let mut y = 8.0;
    let mut row_height: f32 = 0.0;
    let right = width - 8.0;

    for cell in cells {
        match cell {
            None => {
                if x > 8.0 {
                    x = 8.0;
                    y += row_height;
                    row_height = 0.0;
                }
                let height = 20.0;
                placed.push(Cell {
                    kind: CellKind::Separator,
                    outer: Rect::from_min_size(pos2(8.0, y + 8.0), vec2(width - 32.0, 4.0)),
                });
                y += height;
            }
            Some((data_index, favorite_copy)) => {
                let item = &items[*data_index];
                let (item_width, item_height) = if item.featured {
                    (FEATURED_WIDTH, featured_height(ui, item))
                } else {
                    (ITEM_SIZE, ITEM_SIZE)
                };
                let cell_width = item_width + SPACE * 2.0;
                let cell_height = item_height + SPACE * 2.0;
                if x + cell_width > right && x > 8.0 {
                    x = 8.0;
                    y += row_height;
                    row_height = 0.0;
                }
                let cell_x = if rtl { width - x - cell_width } else { x };
                placed.push(Cell {
                    kind: CellKind::Item {
                        data_index: *data_index,
                        favorite_copy: *favorite_copy,
                    },
                    outer: Rect::from_min_size(pos2(cell_x, y), vec2(cell_width, cell_height)),
                });
                x += cell_width;
                row_height = row_height.max(cell_height);
            }
        }
    }
    Placed {
        cells: placed,
        height: y + row_height + 8.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn ordinary_item(
    ui: &mut Ui,
    cell: Rect,
    item: &Item,
    data_index: usize,
    favorite_copy: bool,
    kind: LibraryKind,
    lib: &mut LibraryUiState,
    pal: &Palette,
    time: f64,
    action: &mut Option<Action>,
) -> bool {
    let inner = cell.shrink(SPACE);
    let id = ui
        .scope_id()
        .with(("library-item", kind as u8, favorite_copy, data_index));
    let resp = ui.interact(inner, id, Sense::click());
    let hovered = resp.hovered() || ui.rect_contains_pointer(inner);
    let border = if hovered {
        pal.looks_secondary
    } else {
        pal.ui_black_transparent
    };
    ui.painter().rect_filled(inner, SPACE, pal.ui_white);
    ui.painter()
        .rect_stroke(inner, SPACE, Stroke::new(2.0, border), StrokeKind::Inside);

    // 画像コンテナ（100px 高、幅は内容幅いっぱい）
    let content = Rect::from_min_max(
        pos2(inner.left() + 18.0, inner.top() + 18.0),
        pos2(inner.right() - 18.0, inner.bottom() - 18.0),
    );
    let image_container = Rect::from_min_size(content.min, vec2(content.width(), 100.0));

    if hovered && lib.hovered != Some(data_index) {
        lib.hovered = Some(data_index);
        lib.icon_index = if item.icons.len() > 1 { 1 } else { 0 };
        lib.next_rotate_at = time + 0.3;
    }
    if hovered && !item.icons.is_empty() && item.icons.len() > 1 && time >= lib.next_rotate_at {
        lib.icon_index = (lib.icon_index + 1) % item.icons.len();
        lib.next_rotate_at = time + 0.3;
    }

    if let Some(icon) = item.raw_icon {
        paint_library_thumbnail(ui, image_container, egui::Image::new(icon.source()));
    } else {
        let md5 = if lib.hovered == Some(data_index) && !item.icons.is_empty() {
            item.icons[lib.icon_index % item.icons.len()].as_str()
        } else {
            item.md5ext.as_deref().unwrap_or("")
        };
        if !md5.is_empty() {
            let ext = md5.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("png");
            let url =
                format!("https://cdn.assets.scratch.mit.edu/internalapi/asset/{md5}/get/?x=.{ext}");
            paint_library_thumbnail(ui, image_container, egui::Image::new(url));
        }
    }

    // 名前（幅 80%、省略記号）
    let name_rect = Rect::from_center_size(
        pos2(content.center().x, image_container.bottom() + 4.0 + 9.0),
        vec2(content.width() * 0.8, 18.0),
    );
    frame::text_center(ui, name_rect, &item.name, 16.0, pal.text_primary);

    let rtl = rw_i18n::is_rtl();
    // サウンドの再生ボタン
    if kind == LibraryKind::Sound {
        let playing = lib.playing == Some(data_index);
        let button = if rtl {
            Rect::from_min_size(pos2(inner.left() + 8.0, inner.top() + 8.0), vec2(40.0, 40.0))
        } else {
            Rect::from_min_size(
                pos2(inner.right() - 8.0 - 40.0, inner.top() + 8.0),
                vec2(40.0, 40.0),
            )
        };
        let play_resp = ui.interact(
            button,
            ui.scope_id().with(("sound-play", favorite_copy, data_index)),
            Sense::click(),
        );
        ui.painter()
            .circle_filled(button.center(), 20.0, SOUND_PRIMARY);
        let icon = if playing {
            rw_theme::gui_asset!("components/play-button/icon--stop.svg")
        } else {
            rw_theme::gui_asset!("components/play-button/icon--play.svg")
        };
        frame::image_fit(
            ui,
            Rect::from_center_size(button.center(), vec2(20.0, 20.0)),
            icon,
        );
        if play_resp.clicked() {
            *action = Some(if playing {
                Action::Stop
            } else {
                Action::Play(data_index)
            });
            return hovered;
        }
        // 画像コンテナのホバーで再生 / 離すと停止
        let image_resp = ui.interact(
            image_container,
            ui.scope_id().with(("sound-hover", favorite_copy, data_index)),
            Sense::hover(),
        );
        if image_resp.hovered() && lib.playing != Some(data_index) {
            *action = Some(Action::Play(data_index));
        } else if !image_resp.hovered() && lib.playing == Some(data_index) && !play_resp.hovered() {
            *action = Some(Action::Stop);
        }
    }

    let favorite = is_favorite(lib, item);
    if favorite || hovered {
        let star = if rtl {
            Rect::from_min_size(
                pos2(inner.right() - 8.0 - 32.0, inner.top() + 8.0),
                vec2(32.0, 32.0),
            )
        } else {
            Rect::from_min_size(
                pos2(inner.left() + 8.0, inner.top() + 8.0),
                vec2(32.0, 32.0),
            )
        };
        let star_resp = ui
            .interact(
                star,
                ui.scope_id().with(("favorite", favorite_copy, data_index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let icon = if favorite {
            rw_theme::gui_asset!("components/library-item/favorite-active.svg")
        } else {
            rw_theme::gui_asset!("components/library-item/favorite-inactive.svg")
        };
        frame::image_fit(ui, star, icon);
        if star_resp.clicked() {
            *action = Some(Action::Favorite(data_index));
            return hovered;
        }
    }

    if resp.clicked() {
        *action = Some(Action::Select(data_index));
    }
    hovered
}

/// CSS max-width/max-height preserve the intrinsic aspect ratio and align the image to the top.
fn paint_library_thumbnail(ui: &Ui, rect: Rect, image: egui::Image<'_>) {
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        image.load_for_size(ui.ctx(), rect.size())
    {
        let scale = (rect.width() / texture.size.x)
            .min(rect.height() / texture.size.y)
            .min(1.0);
        let size = texture.size * scale;
        let rect = Rect::from_min_size(pos2(rect.center().x - size.x / 2.0, rect.top()), size);
        ui.painter().image(
            texture.id,
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

const FEATURED_TEXT_WIDTH: f32 = FEATURED_WIDTH - 30.0;
const FEATURED_DESCRIPTION_STYLE: TextStyle = TextStyle::gui(16.0).line_height(22.0);
const FEATURED_METADATA_HEIGHT: f32 = 14.0 + 6.4 + 23.0 + 16.0;

fn featured_height(ui: &Ui, item: &Item) -> f32 {
    let description = text::layout(
        ui.ctx(),
        &item.description,
        FEATURED_DESCRIPTION_STYLE,
        Overflow::Wrap(FEATURED_TEXT_WIDTH),
    );
    let mut height = 4.0; // border
    height += (FEATURED_WIDTH - 4.0) / 2.0 + 3.0; // aspect ratio and inline-image baseline
    height += if item.inset_icon.is_some() { 16.0 } else { 0.0 };
    height += 10.0 + 19.0 + 5.0 + description.size.y + 4.0 + 10.0;
    if item.docs_uri.is_some() || !item.samples.is_empty() {
        height += 36.0;
    }
    if !item.credits.is_empty() {
        height += 30.0;
    }
    if item.bluetooth_required || item.internet_required || item.collaborator.is_some() {
        height += FEATURED_METADATA_HEIGHT;
    }
    height.max(160.0)
}

#[allow(clippy::too_many_arguments)]
fn featured_item(
    ui: &mut Ui,
    cell: Rect,
    item: &Item,
    data_index: usize,
    favorite_copy: bool,
    lib: &mut LibraryUiState,
    pal: &Palette,
    action: &mut Option<Action>,
) -> bool {
    let inner = Rect::from_min_size(
        cell.min + vec2(SPACE, SPACE),
        vec2(FEATURED_WIDTH, cell.height() - SPACE * 2.0),
    );
    let id = ui
        .scope_id()
        .with(("featured-item", favorite_copy, &item.name));
    let resp = ui.interact(inner, id, Sense::click());
    let hovered = resp.hovered() || ui.rect_contains_pointer(inner);
    let border = if hovered {
        pal.looks_secondary
    } else {
        pal.ui_black_transparent
    };
    ui.painter().rect_filled(inner, SPACE, pal.ui_white);
    ui.painter()
        .rect_stroke(inner, SPACE, Stroke::new(2.0, border), StrokeKind::Inside);

    let content = inner.shrink(2.0);
    let image_rect = Rect::from_min_size(content.min, vec2(content.width(), content.width() / 2.0));
    let mut painted_image = false;
    if let Some(icon) = item.raw_icon {
        egui::Image::new(icon.source())
            .maintain_aspect_ratio(false)
            .show_loading_spinner(false)
            .paint_at(ui, image_rect);
        painted_image = true;
    } else if let Some(url) = item.thumbnail_url() {
        // 拡張機能以外でも featured ならこちらを使う（現状は未使用）。
        egui::Image::new(url)
            .maintain_aspect_ratio(false)
            .show_loading_spinner(false)
            .paint_at(ui, image_rect);
        painted_image = true;
    }
    if !painted_image {
        ui.painter().rect_filled(image_rect, 0, pal.ui_tertiary);
    }

    let rtl = rw_i18n::is_rtl();
    let mut y = image_rect.bottom() + 3.0;
    if let Some(inset) = item.inset_icon {
        let inset_outer = if rtl {
            Rect::from_min_size(
                pos2(content.right() - 16.0 - 56.0, y - 40.0),
                vec2(56.0, 56.0),
            )
        } else {
            Rect::from_min_size(pos2(content.left() + 16.0, y - 40.0), vec2(56.0, 56.0))
        };
        ui.painter()
            .rect_filled(inset_outer, CornerRadius::same(8), pal.ui_white);
        ui.painter().rect_filled(
            inset_outer.shrink(4.0),
            CornerRadius::same(4),
            Color32::from_rgb(0x0F, 0xBD, 0x8C),
        );
        egui::Image::new(inset.source()).paint_at(ui, inset_outer.shrink(8.0));
        y = inset_outer.bottom();
    }

    let text_x = if rtl {
        inner.right() - 20.0 - FEATURED_TEXT_WIDTH
    } else {
        inner.left() + 20.0
    };
    let name_rect = Rect::from_min_size(pos2(text_x, y + 10.0), vec2(FEATURED_TEXT_WIDTH, 19.0));
    text::paint_aligned(
        ui.painter(),
        if rtl {
            name_rect.right_center()
        } else {
            name_rect.left_center()
        },
        if rtl {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        },
        &item.name,
        TextStyle::gui(16.0).bold(),
        pal.text_primary,
    );
    let description = text::layout(
        ui.ctx(),
        &item.description,
        FEATURED_DESCRIPTION_STYLE,
        Overflow::Wrap(FEATURED_TEXT_WIDTH),
    );
    let description_top = name_rect.bottom() + 5.0;
    description.paint(
        ui.painter(),
        pos2(
            if rtl {
                name_rect.right() - description.size.x
            } else {
                text_x
            },
            description_top,
        ),
        pal.text_primary,
    );
    let mut bottom = description_top + description.size.y + 4.0 + 10.0;
    let text_width = FEATURED_TEXT_WIDTH;

    if !item.credits.is_empty() {
        let prefix = format!("{} ", rw_i18n::t("tw.createdBy", "Created by:"));
        let style = TextStyle::gui(14.0);
        let mut cx = text_x;
        let max_x = text_x + text_width;
        let prefix_w = text::measure(ui.ctx(), &prefix, style).x;
        text::paint_aligned(
            ui.painter(),
            pos2(cx, bottom + 10.0),
            Align2::LEFT_CENTER,
            &prefix,
            style,
            pal.text_primary,
        );
        cx += prefix_w;
        for (idx, credit) in item.credits.iter().enumerate() {
            let name_w = text::measure(ui.ctx(), &credit.name, style).x;
            if cx + name_w > max_x && idx > 0 {
                break;
            }
            let rect = Rect::from_min_size(pos2(cx, bottom), vec2(name_w.min(max_x - cx), 20.0));
            text::paint_aligned(
                ui.painter(),
                rect.left_center(),
                Align2::LEFT_CENTER,
                &credit.name,
                style,
                pal.text_primary,
            );
            if let Some(link) = &credit.link {
                underline(ui, rect, pal.text_primary);
                let resp = ui
                    .interact(
                        rect,
                        ui.scope_id().with(("credit-link", data_index, idx)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    *action = Some(Action::OpenUrl(link.clone()));
                }
            }
            cx += name_w;
            if idx + 1 < item.credits.len() {
                let sep = ", ";
                let sep_w = text::measure(ui.ctx(), sep, style).x;
                if cx + sep_w <= max_x {
                    text::paint_aligned(
                        ui.painter(),
                        pos2(cx, bottom + 10.0),
                        Align2::LEFT_CENTER,
                        sep,
                        style,
                        pal.text_primary,
                    );
                }
                cx += sep_w;
            }
        }
        bottom += 30.0;
    }

    if item.bluetooth_required || item.internet_required || item.collaborator.is_some() {
        let rect = Rect::from_min_size(
            pos2(content.left() + 20.0, bottom),
            vec2(content.width() - 40.0, FEATURED_METADATA_HEIGHT),
        );
        let column_width = rect.width() / 2.0;
        let mut y = rect.top();
        let req_x = if rtl { rect.right() } else { rect.left() };
        let req_align = if rtl { Align2::RIGHT_TOP } else { Align2::LEFT_TOP };
        if item.bluetooth_required || item.internet_required {
            text::paint_aligned(
                ui.painter(),
                pos2(req_x, y),
                req_align,
                rw_i18n::t("gui.extensionLibrary.requires", "Requires"),
                TextStyle::gui(12.0),
                Color32::from_rgba_unmultiplied(87, 94, 117, 191),
            );
            y += 14.0 + 6.4;
            let mut x = if rtl { rect.right() - 20.0 } else { rect.left() };
            if item.bluetooth_required {
                frame::image_fit(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(20.0, 20.0)),
                    rw_theme::gui_asset!("components/library-item/bluetooth.svg"),
                );
                if rtl { x -= 24.0; } else { x += 24.0; }
            }
            if item.internet_required {
                frame::image_fit(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(20.0, 20.0)),
                    rw_theme::gui_asset!("components/library-item/internet-connection.svg"),
                );
            }
        }
        if let Some(collaborator) = item.collaborator.as_deref() {
            let col_x = if rtl {
                rect.right() - column_width
            } else {
                rect.left() + column_width
            };
            text::paint_aligned(
                ui.painter(),
                pos2(col_x, rect.top()),
                req_align,
                rw_i18n::t("gui.extensionLibrary.collaboration", "Collaboration with"),
                TextStyle::gui(12.0),
                Color32::from_rgba_unmultiplied(87, 94, 117, 191),
            );
            text::paint_aligned(
                ui.painter(),
                pos2(col_x, rect.top() + 14.0 + 6.4),
                req_align,
                collaborator,
                TextStyle::gui(12.0).bold(),
                pal.text_primary,
            );
        }
        bottom = rect.bottom();
    }

    if item.docs_uri.is_some() || !item.samples.is_empty() {
        let mut x = text_x;
        if let Some(url) = item.docs_uri.as_deref() {
            let label = rw_i18n::t("tw.documentation", "Documentation");
            let width = text::measure(ui.ctx(), &label, TextStyle::gui(16.0)).x;
            let rect = Rect::from_min_size(pos2(x, bottom), vec2(width, 20.0));
            let resp = ui
                .interact(
                    rect,
                    ui.scope_id().with(("docs-link", favorite_copy, data_index)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            frame::text_left(ui, rect, &label, 16.0, pal.text_primary);
            underline(ui, rect, pal.text_primary);
            if resp.clicked() {
                *action = Some(Action::OpenUrl(url.to_string()));
            }
            x += width + 16.0;
        }
        if let Some((href, _)) = item.samples.first() {
            let label = rw_i18n::t("tw.sample", "Sample project");
            let width = text::measure(ui.ctx(), &label, TextStyle::gui(16.0)).x;
            let rect = Rect::from_min_size(pos2(x, bottom), vec2(width, 20.0));
            let resp = ui
                .interact(
                    rect,
                    ui.scope_id()
                        .with(("sample-link", favorite_copy, data_index)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            frame::text_left(ui, rect, &label, 16.0, pal.text_primary);
            underline(ui, rect, pal.text_primary);
            if resp.clicked() {
                *action = Some(Action::OpenUrl(href.clone()));
            }
        }
    }

    let favorite = is_favorite(lib, item);
    if favorite || hovered {
        let star = if rtl {
            Rect::from_min_size(
                pos2(inner.right() - 8.0 - 32.0, inner.top() + 8.0),
                vec2(32.0, 32.0),
            )
        } else {
            Rect::from_min_size(
                pos2(inner.left() + 8.0, inner.top() + 8.0),
                vec2(32.0, 32.0),
            )
        };
        let star_resp = ui
            .interact(
                star,
                ui.scope_id()
                    .with(("featured-favorite", favorite_copy, data_index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let icon = if favorite {
            rw_theme::gui_asset!("components/library-item/favorite-active.svg")
        } else {
            rw_theme::gui_asset!("components/library-item/favorite-inactive.svg")
        };
        frame::image_fit(ui, star, icon);
        if star_resp.clicked() {
            *action = Some(Action::Favorite(data_index));
            return hovered;
        }
    }

    if resp.clicked() {
        *action = Some(Action::Select(data_index));
    }
    hovered
}

fn underline(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter().line_segment(
        [
            pos2(rect.left(), rect.bottom() - 2.0),
            pos2(rect.right(), rect.bottom() - 2.0),
        ],
        Stroke::new(1.0, color),
    );
}

// ---------------------------------------------------------------------------
// 選択
// ---------------------------------------------------------------------------

/// ライブラリの項目を選んだときの処理。scratch-vm のメソッド名は modals.rs 冒頭に一覧がある。
fn select(
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    kind: LibraryKind,
    item: &Item,
) {
    let _ = theme;
    if let Some(href) = item.href.as_deref() {
        open_url(rt, href);
        state.modals.close();
        return;
    }

    match kind {
        LibraryKind::Extension => {
            let extension_id = item.extension_id.as_deref().unwrap_or("");
            if extension_id == "custom_extension" {
                state.modals.close();
                state.modals.open(ModalKind::CustomExtension);
                return;
            }
            if extension_id == "procedures_enable_return" {
                rt.send(Command::Raw {
                    method: "procedures.enableReturn".into(),
                    args_json: "[]".into(),
                });
            } else {
                let url = item.extension_url.as_deref().unwrap_or(extension_id);
                rt.send(Command::Raw {
                    method: "extensionManager.loadExtensionURL".into(),
                    args_json: serde_json::to_string(&[url]).unwrap_or_default(),
                });
            }
        }
        LibraryKind::Sprite => {
            if let Some(raw) = &item.raw_sprite {
                let mut sprite = raw.clone();
                let (x, y) = random_sprite_position();
                if let Some(object) = sprite.as_object_mut() {
                    object.insert("x".into(), serde_json::json!(x));
                    object.insert("y".into(), serde_json::json!(y));
                }
                let json = serde_json::to_string(&sprite).unwrap_or_default();
                rt.send(Command::Raw {
                    method: "addSprite".into(),
                    args_json: serde_json::to_string(&[json]).unwrap_or_default(),
                });
            }
        }
        LibraryKind::Costume => {
            if let Some(costume) = &item.costume {
                let vm_costume = serde_json::json!({
                    "name": costume.name,
                    "rotationCenterX": costume.rotation_center_x,
                    "rotationCenterY": costume.rotation_center_y,
                    "bitmapResolution": costume.bitmap_resolution,
                    "skinId": serde_json::Value::Null,
                });
                rt.send(Command::Raw {
                    method: "addCostumeFromLibrary".into(),
                    args_json: serde_json::to_string(&serde_json::json!([
                        costume.md5ext,
                        vm_costume
                    ]))
                    .unwrap_or_default(),
                });
            }
        }
        LibraryKind::Backdrop => {
            if let Some(costume) = &item.costume {
                let vm_backdrop = serde_json::json!({
                    "name": costume.name,
                    "rotationCenterX": costume.rotation_center_x,
                    "rotationCenterY": costume.rotation_center_y,
                    "bitmapResolution": costume.bitmap_resolution,
                    "skinId": serde_json::Value::Null,
                });
                rt.send(Command::Raw {
                    method: "addBackdrop".into(),
                    args_json: serde_json::to_string(&serde_json::json!([
                        costume.md5ext,
                        vm_backdrop
                    ]))
                    .unwrap_or_default(),
                });
            }
        }
        LibraryKind::Sound => {
            if state.modals.library.playing.is_some() {
                rt.send(Command::Raw { method: "stopSoundPreview".into(), args_json: "[]".into() });
            }
            if let Some(sound) = &item.sound {
                let vm_sound = serde_json::json!({
                    "format": sound.data_format,
                    "md5": sound.md5ext,
                    "rate": sound.rate,
                    "sampleCount": sound.sample_count,
                    "name": sound.name,
                });
                rt.send(Command::Raw {
                    method: "addSound".into(),
                    args_json: serde_json::to_string(&[vm_sound]).unwrap_or_default(),
                });
            }
        }
    }
    state.modals.close();
}

/// `lib/randomize-sprite-position.js`（乱数はプロセス内で簡易 LCG）。
fn random_sprite_position() -> (i64, i64) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0x9E3779B97F4A7C15);
    let mut x = SEED.fetch_add(0x9E3779B97F4A7C15, Ordering::Relaxed);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 27;
    let rx = (x & 0xFFFF) as f64 / 65535.0;
    let ry = ((x >> 16) & 0xFFFF) as f64 / 65535.0;
    (
        ((200.0 * rx) - 100.0).floor() as i64,
        ((100.0 * ry) - 50.0).floor() as i64,
    )
}

/// 変数プロンプトの結果を `addVariable` 相当のコマンドにするためのヘルパ。
/// ブロックエディタ側が結果を受け取って使う。
pub fn variable_prompt_command(
    outcome: &rw_core::PromptOutcome,
    is_list: bool,
    target: &str,
) -> Command {
    let method = if is_list {
        "createList"
    } else {
        "createVariable"
    };
    let scope = match outcome.scope {
        VariableScope::Global => "global",
        VariableScope::Local => "local",
    };
    Command::Raw {
        method: method.into(),
        args_json: serde_json::to_string(&[
            serde_json::json!(outcome.value),
            serde_json::json!(scope),
            serde_json::json!(target),
            serde_json::json!(outcome.is_cloud),
        ])
        .unwrap_or_default(),
    }
}
