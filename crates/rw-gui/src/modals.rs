//! モーダル・ライブラリ・設定・プロンプト・アラート・ローダー。
//!
//! 見た目は `reference/scratch-gui/src/components/{modal,library,library-item,tag-button,
//! tw-settings-modal,prompt,alerts,loader,tw-custom-extension-modal,tw-restore-point-modal}` と
//! `containers/*-library.jsx` の CSS / JSX を 1:1 で写している（1rem = 16px）。
//!
//! # 他のクレートから使う API
//!
//! 状態は `rw_core::AppState::modals`（[`rw_core::Modals`]）に置いてある。UI を描くのは
//! `rw-app` が毎フレーム呼ぶ [`show`] だけ。
//!
//! ```ignore
//! // ライブラリを開く
//! rw_gui::modals::open_library(&mut state, LibraryKind::Sprite);
//! // 変数名プロンプトを開き、結果を後で受け取る
//! let id = rw_gui::modals::prompt(&mut state, PromptRequest::variable(0, "New Variable", "Variable name"));
//! if let Some(result) = state.modals.take_prompt_result_matching(id) { /* … */ }
//! // アラート
//! state.modals.alert(Alert::warn("Could not save"));
//! ```
//!
//! # scratch-vm に送るメソッド名（`Command::Raw`）
//!
//! ライブラリ:
//! - `addSprite` … 引数 `[JSON.stringify(sprite)]`（`x`/`y` はランダム化済み）
//! - `addCostumeFromLibrary` … `[md5ext, {name, rotationCenterX, rotationCenterY, bitmapResolution, skinId: null}]`
//! - `addBackdrop` … `[md5ext, {name, rotationCenterX, rotationCenterY, bitmapResolution, skinId: null}]`
//! - `addSound` … `[{format, md5, rate, sampleCount, name}]`（`md5` は `md5ext`）
//! - `extensionManager.loadExtensionURL` … `[url]`
//! - `procedures.enableReturn` … `[]`（Custom Reporters）
//! - `playSoundPreview` / `stopSoundPreview` … `[md5ext]`
//!
//! 設定（`containers/tw-settings-modal.jsx` と同じ呼び出し）:
//! - `Command::SetFramerate` / `Command::SetInterpolation`
//! - `renderer.setUseHighQualityRender` … `[bool]`
//! - `setCompilerOptions` … `[{warpTimer: bool}]` / `[{enabled: bool}]`
//! - `setRuntimeOptions` … `[{maxClones: null|300}]` / `[{fencing: bool}]` / `[{miscLimits: bool}]`
//!   （`maxClones: null` は Infinity の意味。ホスト側で解釈する）
//! - `setStageSize` … `[width, height]`
//! - `storeProjectOptions` … `[]`
//! - `setFramerate` … `[fps]`（30/60 以外のカスタム値）
//!
//! その他:
//! - `openURL` … `[url]`（ホストが `window.open` する）
//! - `setExtensionUnsandboxed` … `[urls]`（カスタム拡張機能モーダル）
//! - `restorePoints.load` / `restorePoints.export` … `[label]`
//!
//! まだホスト側（`rw-bridge` / `web/`）が実装していないメソッドは、届かなければ無視される。

mod alerts;
mod custom_extension;
pub mod data;
mod dialogs;
mod frame;
mod library;
mod loader;
mod prompt;
mod settings;

use rw_bridge::Runtime;
use rw_core::{AppState, LibraryKind, ModalKind, PromptRequest};
use rw_theme::Theme;

// rw-app の install_image_loaders が https:// のサムネイルを読めるよう、
// このクレートで egui_extras の `http` feature を有効にしている。
use egui_extras as _;

pub use dialogs::open_about;
pub use library::variable_prompt_command;
pub use settings::open_framerate_prompt;

/// モーダルを開く（他クレート向けの入口）。
pub fn open(state: &mut AppState, kind: ModalKind) {
    state.modals.open(kind);
}

/// ライブラリを開く。検索・タグ・ホバー状態はリセットされる。
pub fn open_library(state: &mut AppState, kind: LibraryKind) {
    state.modals.open_library(kind);
}

/// 最前面のモーダルを閉じる。
pub fn close(state: &mut AppState) {
    state.modals.close();
}

/// プロンプトを開き、割り当てた ID を返す。
pub fn prompt(state: &mut AppState, request: PromptRequest) -> u64 {
    state.modals.request_prompt(request)
}

/// 毎フレーム呼ぶ。アラート → ローダー → モーダル（下から上）の順に描く。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    #[cfg(not(target_arch = "wasm32"))]
    open_debug_modal_if_requested(state);
    alerts::show(ctx, state, rt, theme);
    loader::show(ctx, state, theme);

    for kind in state.modals.stack() {
        match kind {
            ModalKind::Library(library_kind) => library::show(ctx, state, rt, theme, library_kind),
            ModalKind::Settings => settings::show(ctx, state, rt, theme),
            ModalKind::Prompt => prompt::show(ctx, state, rt, theme),
            ModalKind::CustomExtension => custom_extension::show(ctx, state, rt, theme),
            ModalKind::Confirm
            | ModalKind::RestorePoints
            | ModalKind::InvalidProject
            | ModalKind::About => dialogs::show(ctx, state, rt, theme, kind),
        }
    }
}

/// 開発用: 環境変数 `RUSTWARP_MODAL` で指定したモーダルを起動時に開く。
/// 通常起動（未設定）では何もしない。
#[cfg(not(target_arch = "wasm32"))]
fn open_debug_modal_if_requested(state: &mut AppState) {
    {
        use std::sync::OnceLock;
        static REQUESTED: OnceLock<String> = OnceLock::new();
        let requested =
            REQUESTED.get_or_init(|| std::env::var("RUSTWARP_MODAL").unwrap_or_default());
        if requested.is_empty() {
            return;
        }
        if state.modals.any_modal_open() || state.modals.loader.visible {
            return;
        }
        match requested.as_str() {
            "sprites" => open_library(state, LibraryKind::Sprite),
            "costumes" => open_library(state, LibraryKind::Costume),
            "backdrops" => open_library(state, LibraryKind::Backdrop),
            "sounds" => open_library(state, LibraryKind::Sound),
            "extensions" => open_library(state, LibraryKind::Extension),
            "settings" => open(state, ModalKind::Settings),
            "prompt" => {
                let mut request = PromptRequest::variable(
                    0,
                    rw_i18n::t("gui.gui.newVariable", "New Variable"),
                    rw_i18n::t("gui.gui.variableName", "Variable name"),
                );
                request.kind = rw_core::PromptKind::Variable {
                    show_variable_options: true,
                    is_stage: false,
                    show_list_message: false,
                    show_cloud_option: true,
                    can_add_cloud_variable: true,
                    is_adding_cloud_variable_scratch_safe: true,
                };
                prompt(state, request);
            }
            "custom" => open(state, ModalKind::CustomExtension),
            "about" => open(state, ModalKind::About),
            "invalid" => state
                .modals
                .show_invalid_project("Corrupted zip: unexpected end of file"),
            "restore" => {
                state.modals.restore_points.points = vec![
                    rw_core::RestorePoint {
                        label: "2026-11-27 18:24:03".into(),
                        size_bytes: 1_240_000,
                    },
                    rw_core::RestorePoint {
                        label: "2026-11-27 18:19:03".into(),
                        size_bytes: 1_190_000,
                    },
                ];
                open(state, ModalKind::RestorePoints);
            }
            "confirm" => {
                state.modals.request_confirm(rw_core::ConfirmRequest {
                    id: 0,
                    title: "Are you sure?".into(),
                    message: "This extension is incompatible with Scratch. Projects made with it cannot be uploaded to the Scratch website. Are you sure you want to enable it?".into(),
                    confirm_label: "OK".into(),
                    danger: true,
                });
            }
            "alerts" => {
                use std::sync::atomic::{AtomicBool, Ordering};
                static ALERTS_OPENED: AtomicBool = AtomicBool::new(false);
                if !ALERTS_OPENED.swap(true, Ordering::Relaxed) {
                    state
                        .modals
                        .alert(rw_core::Alert::warn("Could not save the project."));
                    state
                        .modals
                        .alert(rw_core::Alert::success("Project saved."));
                }
            }
            "loader" => {
                state.modals.show_loader(
                    rw_core::LoaderTitle::LoadingProject,
                    "Downloading assets (3/12) …",
                    0.25,
                );
            }
            _ => {}
        }
    }
}

pub(crate) fn paint_spinner(
    painter: &egui::Painter,
    center: egui::Pos2,
    diameter: f32,
    track: egui::Color32,
    highlight: egui::Color32,
) {
    let radius = (diameter - 3.0) / 2.0;
    painter.circle_stroke(center, radius, egui::Stroke::new(3.0, track));
    let arc: Vec<_> = (0..=16)
        .map(|step| {
            let angle = -std::f32::consts::FRAC_PI_4 * (1.0 + step as f32 / 8.0);
            center + egui::Vec2::angled(angle) * radius
        })
        .collect();
    painter.add(egui::Shape::line(arc, egui::Stroke::new(3.0, highlight)));
}
