//! ステージの下・右列のターゲットペイン。
//!
//! 再現元: `reference/scratch-gui/src/components/target-pane/`, `sprite-info/`,
//! `sprite-selector/`, `sprite-selector-item/`, `stage-selector/`, `action-menu/`。
//!
//! # ランタイムに送るコマンド
//!
//! 専用の [`Command`] があるものはそれを使い、無いものは scratch-vm の
//! メソッド名をそのまま `Command::Raw { method, args_json }` で送る。
//!
//! | method | args | 元の呼び出し |
//! |---|---|---|
//! | `postSpriteInfo` | `{"x":…}` / `{"y":…}` / `{"size":…}` / `{"direction":…}` / `{"visible":…}` / `{"rotationStyle":"all around"}` | `vm.postSpriteInfo` |
//! | `renameSprite` | `{"target":id,"name":"…"}` | `vm.renameSprite(id, name)` |
//! | `deleteSprite` | `{"target":id}` | `vm.deleteSprite(id)` |
//! | `duplicateSprite` | `{"target":id}` | `vm.duplicateSprite(id)` |
//! | `exportSprite` | `{"target":id}` | `vm.exportSprite(id)` |
//! | `reorderTarget` | `{"target_index":1始まり,"new_index":1始まり}` | `vm.reorderTarget`（ステージを数えない） |
//! | `getCostumeThumbnail` | `{"target":id,"index":n}` | 独自。PNG を `Event::CostumeThumbnail` で返す |
//! | `openSpriteLibrary` / `openBackdropLibrary` | `{}` | ライブラリを開く（ホスト側） |
//! | `uploadSprite` / `uploadBackdrop` | `{}` | ファイル選択（ホスト側） |
//! | `surpriseSprite` / `surpriseBackdrop` | `{}` | ランダム追加（ホスト側） |
//! | `paintNewSprite` / `paintNewBackdrop` | `{}` | 空のアセットを追加（ホスト側） |
//!
//! 選択は [`Command::SetEditingTarget`]。
//!
//! # サムネイル
//!
//! スプライトとステージのサムネイルは `getCostumeThumbnail` を要求し、
//! `rw_core::Event::CostumeThumbnail` → `AppState::costume_thumbnails` で受け取る。
//! 届くまでは灰色のプレースホルダーを描く。

use egui::{CornerRadius, Pos2, Rect, Ui};
use rw_bridge::Runtime;
use rw_core::AppState;
#[cfg(not(target_arch = "wasm32"))]
use rw_core::{Costume, Sound, Target};
use rw_theme::{Theme, metrics};

pub(crate) mod action_menu;
pub(crate) mod folders_ui;
pub(crate) mod selector_item;
mod sprite_info;
mod sprite_list;
mod stage_selector;
pub(crate) mod thumbnails;
pub(crate) mod widgets;

pub(crate) use widgets::ContextMenuItem;

/// Paint the active costume in the Code panel using the shared thumbnail cache.
pub fn paint_costume_watermark(ui: &Ui, state: &AppState, panel: Rect) {
    let Some(target) = state.editing() else {
        return;
    };
    let Some(source) = thumbnails::source(state, &target.id, target.current_costume) else {
        return;
    };
    let image = egui::Image::new(source);
    let limit = egui::Vec2::splat(48.0);
    let Ok(egui::load::TexturePoll::Ready { texture }) = image.load_for_size(ui.ctx(), limit)
    else {
        return;
    };
    let size = texture.size * (48.0 / texture.size.max_elem()).min(1.0);
    let rect = Rect::from_min_size(panel.right_top() + egui::vec2(-20.0 - size.x, 20.0), size);
    image.tint(egui::Color32::from_white_alpha(89)).paint_at(ui, rect);
}

pub fn show(ui: &mut Ui, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    debug_fill(state);

    let full = ui.available_rect_before_wrap();
    if full.width() <= 1.0 || full.height() <= 1.0 {
        return;
    }
    ui.painter().rect_filled(full, 0.0, theme.ui_primary);

    thumbnails::request_visible(ui.ctx(), state, rt);

    // ステージ以外のスプライトインデックス（state を可変参照で sprite_list へ渡せるように分離）。
    let sprite_indices: Vec<usize> = state
        .targets
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (!t.is_stage).then_some(i))
        .collect();
    let stage_index = state.targets.iter().position(|t| t.is_stage);
    let editing = state.editing().filter(|t| !t.is_stage).cloned();

    let content = full;
    if content.width() <= 100.0 || content.height() <= 20.0 {
        return;
    }

    let rtl = rw_i18n::is_rtl();
    let stage_w = 72.0;
    let (selector_rect, stage_rect) = if rtl {
        let stage_rect = Rect::from_min_max(
            content.min,
            Pos2::new(content.left() + stage_w, content.bottom()),
        );
        let selector_rect = Rect::from_min_max(
            Pos2::new(stage_rect.right() + metrics::SPACE, content.top()),
            content.right_bottom(),
        );
        (selector_rect, stage_rect)
    } else {
        let selector_rect = Rect::from_min_max(
            content.min,
            Pos2::new(content.right() - stage_w - metrics::SPACE, content.bottom()),
        );
        let stage_rect = Rect::from_min_max(
            Pos2::new(content.right() - stage_w, content.top()),
            content.right_bottom(),
        );
        (selector_rect, stage_rect)
    };
    crate::drop_zones::DropZones::update(ui.ctx(), |zones| {
        zones.sprite_selector = Some(selector_rect);
        zones.stage_selector = Some(stage_rect);
    });

    // sprite-selector: 上角丸 8、1px の枠、下は枠なし、背景 ui-secondary。
    let outer_radius = CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    let painter = ui.painter();
    painter.rect_filled(selector_rect, outer_radius, theme.ui_black_transparent);
    let inner = Rect::from_min_max(
        selector_rect.min + egui::vec2(1.0, 1.0),
        Pos2::new(selector_rect.right() - 1.0, selector_rect.bottom() + 1.0),
    );
    painter.rect_filled(
        inner,
        CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        },
        theme.ui_secondary,
    );

    let info_rect = Rect::from_min_size(
        inner.min,
        egui::vec2(inner.width(), sprite_info::HEIGHT.min(inner.height())),
    );
    sprite_info::show(ui, info_rect, editing.as_ref(), rt, theme);

    let list_rect = Rect::from_min_max(Pos2::new(inner.left(), info_rect.bottom()), inner.max);
    let mut drop_targets = Vec::with_capacity(sprite_indices.len() + 1);
    sprite_list::show(
        ui,
        list_rect,
        &sprite_indices,
        state,
        rt,
        theme,
        &mut drop_targets,
    );
    state.block_drop_targets = drop_targets;
    crate::backpack::accept(ui.ctx(), selector_rect, None, &[crate::backpack::Kind::Sprite], None);

    // 追加ボタン（LTR: `bottom: .75rem; right: 1rem;`, RTL: `left: 1rem;`）
    let main_rect = Rect::from_center_size(
        Pos2::new(
            if rtl {
                selector_rect.left() + 16.0 + widgets::MAIN_BUTTON / 2.0
            } else {
                selector_rect.right() - 16.0 - widgets::MAIN_BUTTON / 2.0
            },
            selector_rect.bottom() - 12.0 - widgets::MAIN_BUTTON / 2.0,
        ),
        egui::Vec2::splat(widgets::MAIN_BUTTON),
    );
    let mut spec = action_menu::ActionMenuSpec {
        title: rw_i18n::t("gui.spriteSelector.addSpriteFromLibrary", "Choose a Sprite"),
        main_icon: rw_theme::gui_asset!("components/action-menu/icon--sprite.svg"),
        main_action: rw_core::Command::OpenLibrary { kind: rw_core::LibraryKind::Sprite },
        more: vec![
            action_menu::MoreButton {
                title: rw_i18n::t("gui.spriteSelector.addSpriteFromFile", "Upload Sprite"),
                icon: rw_theme::gui_asset!("components/action-menu/icon--file-upload.svg"),
                action: widgets::raw("uploadSprite", "{}".to_string()),
            },
            action_menu::MoreButton {
                title: rw_i18n::t("gui.spriteSelector.addSpriteFromSurprise", "Surprise"),
                icon: rw_theme::gui_asset!("components/action-menu/icon--surprise.svg"),
                action: widgets::raw("surpriseSprite", "{}".to_string()),
            },
            action_menu::MoreButton {
                title: rw_i18n::t("gui.spriteSelector.addSpriteFromPaint", "Paint"),
                icon: rw_theme::gui_asset!("components/action-menu/icon--paint.svg"),
                action: widgets::raw("paintNewSprite", "{}".to_string()),
            },
            action_menu::MoreButton {
                title: rw_i18n::t("gui.spriteSelector.addSpriteFromLibrary", "Choose a Sprite"),
                icon: rw_theme::gui_asset!("components/action-menu/icon--search.svg"),
                action: rw_core::Command::OpenLibrary { kind: rw_core::LibraryKind::Sprite },
            },
        ],
        tooltip_place: if rtl {
            widgets::TooltipPlace::Right
        } else {
            widgets::TooltipPlace::Left
        },
    };
    action_menu::apply_default(ui.ctx(), "sprite", &mut spec);
    action_menu::show(
        ui,
        egui::Id::unique("rw_sprite_add_menu"),
        main_rect,
        &spec,
        state,
        rt,
        theme,
    );

    let stage_id = stage_index.and_then(|idx| state.targets.get(idx).map(|s| s.id.clone()));
    let stage_selected = stage_id
        .as_deref()
        .is_some_and(|id| state.editing_target.as_deref() == Some(id));
    stage_selector::show(
        ui,
        stage_rect,
        stage_index,
        stage_selected,
        state,
        rt,
        theme,
    );
    if let Some(stage_id) = stage_id.as_deref() {
        crate::backpack::accept(
            ui.ctx(), stage_rect, Some(stage_id),
            &[crate::backpack::Kind::Costume, crate::backpack::Kind::Sound, crate::backpack::Kind::Script],
            Some(egui::pos2(30.0 / 0.675, 30.0 / 0.675)),
        );
    }
}

/// 開発用。`RUSTWARP_DEBUG_TARGETS=1` のときだけ偽のスプライトを入れる（既定では無効）。
fn debug_fill(state: &mut AppState) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if state.targets.is_empty() && std::env::var_os("RUSTWARP_DEBUG_TARGETS").is_some() {
            state.targets = sample_targets();
            state.editing_target = Some("sprite-1".to_string());
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = state;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sample_targets() -> Vec<Target> {
    let costume = |name: &str, w: f64, h: f64| Costume {
        name: name.to_string(),
        data_format: "svg".to_string(),
        bitmap_resolution: 1.0,
        size: Some([w, h]),
        ..Costume::default()
    };
    let mut targets = vec![Target {
        id: "stage".to_string(),
        name: "Stage".to_string(),
        is_stage: true,
        current_costume: 0,
        costumes: vec![costume("backdrop1", 480.0, 360.0)],
        sounds: vec![Sound {
            name: "pop".to_string(),
            data_format: "wav".to_string(),
            rate: 48000,
            sample_count: 24000,
            ..Sound::default()
        }],
        ..Target::default()
    }];
    let names = [
        "Sprite1", "Sprite2", "Sprite3", "Sprite4", "Sprite5", "Sprite6", "Sprite7", "Sprite8",
    ];
    for (i, name) in names.iter().enumerate() {
        targets.push(Target {
            id: format!("sprite-{}", i + 1),
            name: name.to_string(),
            x: (i as f64 - 3.0) * 40.0,
            y: 0.0,
            size: 100.0,
            direction: 90.0,
            visible: i != 2,
            rotation_style: "all around".to_string(),
            current_costume: 0,
            costumes: if i == 0 {
                vec![
                    costume("costume1", 100.0, 100.0),
                    costume("costume2 two", 48.0, 64.0),
                    costume("costume3", 200.0, 120.0),
                ]
            } else {
                vec![costume(&format!("costume{}", i + 1), 100.0, 100.0)]
            },
            sounds: if i == 0 {
                vec![
                    Sound {
                        name: "pop".into(),
                        data_format: "wav".into(),
                        rate: 48000,
                        sample_count: 24000,
                        ..Sound::default()
                    },
                    Sound {
                        name: "meow".into(),
                        data_format: "wav".into(),
                        rate: 44100,
                        sample_count: 66150,
                        ..Sound::default()
                    },
                ]
            } else {
                Vec::new()
            },
            ..Target::default()
        });
    }
    targets
}

/// Draw the editing sprite's costume at the top right (LTR) or top left (RTL) of the block workspace.
pub fn show_watermark(ui: &egui::Ui, state: &AppState, panel: egui::Rect) {
    let Some(target) = state.editing() else {
        return;
    };
    let Some(source) = thumbnails::source(state, &target.id, target.current_costume) else {
        return;
    };
    let rtl = rw_i18n::is_rtl();
    let bounds = if rtl {
        egui::Rect::from_min_size(
            panel.left_top() + egui::vec2(20.0, 20.0),
            egui::vec2(48.0, 48.0),
        )
    } else {
        egui::Rect::from_min_size(
            panel.right_top() + egui::vec2(-68.0, 20.0),
            egui::vec2(48.0, 48.0),
        )
    };
    let image = egui::Image::new(source);
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        image.load_for_size(ui.ctx(), bounds.size())
    {
        let scale = (bounds.width() / texture.size.x).min(bounds.height() / texture.size.y).min(1.0);
        let rect = if rtl {
            egui::Rect::from_min_size(bounds.left_top(), texture.size * scale)
        } else {
            egui::Rect::from_min_size(
                bounds.right_top() - egui::vec2(texture.size.x * scale, 0.0),
                texture.size * scale,
            )
        };
        egui::Image::new(egui::ImageSource::Texture(texture))
            .tint(egui::Color32::from_white_alpha(89))
            .paint_at(ui, rect);
    }
}
