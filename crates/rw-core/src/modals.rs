//! モーダル・ライブラリ・プロンプト・アラート・ローダーの共有状態。
//!
//! ここには UI フレームワークに依存しないデータだけを置く。実際の描画は
//! `rw_gui::modals`（L5 担当）が行い、他のクレート（ブロックエディタなど）は
//! [`Modals`] のメソッドだけを使ってモーダルを開いたり結果を取り出したりできる。
//!
//! # 例
//!
//! ```ignore
//! // プロンプトを開く（ブロックエディタの変数名入力など）
//! let id = state.modals.request_prompt(PromptRequest { /* … */ });
//! // 後で結果を確認する
//! if let Some(outcome) = state.modals.take_prompt_result() {
//!     if outcome.id == id {
//!         println!("{}", outcome.value);
//!     }
//! }
//! ```

use crate::Command;
use serde::{Deserialize, Serialize};

/// ライブラリの種類。`components/library/` を使う 5 つの画面。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibraryKind {
    Sprite,
    Costume,
    Backdrop,
    Sound,
    Extension,
}

/// 最前面に 1 枚だけ表示するモーダル。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModalKind {
    Library(LibraryKind),
    Settings,
    /// プロンプト。内容は [`Modals::prompt`] にある。
    Prompt,
    /// 「カスタム拡張機能を読み込む」モーダル。
    CustomExtension,
    /// 確認ダイアログ。内容は [`Modals::confirm`] にある。
    Confirm,
    /// リストアポイント（自動保存）管理。
    RestorePoints,
    SoundRecorder,
    /// プロジェクトを読み込めなかったときのエラー表示。
    InvalidProject,
    /// About / Credits。
    About,
}

/// 変数のスコープ。scratch-vm の `addVariable` と同じ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VariableScope {
    #[default]
    Global,
    Local,
}

/// プロンプトの種類。変数名入力か、単純なテキスト入力か。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// `components/prompt/prompt.jsx`（変数 / リスト名）。
    Variable {
        show_variable_options: bool,
        is_stage: bool,
        show_list_message: bool,
        show_cloud_option: bool,
        can_add_cloud_variable: bool,
        is_adding_cloud_variable_scratch_safe: bool,
    },
    /// 汎用テキスト入力（TurboWarp の「New framerate:」など）。
    Text,
}

/// プロンプトを開くときに渡す内容。文字列は呼び出し側で翻訳済みのものを渡す。
#[derive(Clone, Debug)]
pub struct PromptRequest {
    pub id: u64,
    pub title: String,
    pub label: String,
    pub default_value: String,
    /// 編集中の値（UI が書き換える）。
    pub value: String,
    pub global_selected: bool,
    pub cloud_selected: bool,
    pub kind: PromptKind,
}

impl PromptRequest {
    /// 変数 / リスト名のプロンプト。
    pub fn variable(id: u64, title: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            label: label.into(),
            default_value: String::new(),
            value: String::new(),
            global_selected: true,
            cloud_selected: false,
            kind: PromptKind::Variable {
                show_variable_options: true,
                is_stage: false,
                show_list_message: false,
                show_cloud_option: false,
                can_add_cloud_variable: false,
                is_adding_cloud_variable_scratch_safe: true,
            },
        }
    }

    /// 1 行テキストのプロンプト。
    pub fn text(
        id: u64,
        title: impl Into<String>,
        label: impl Into<String>,
        default_value: impl Into<String>,
    ) -> Self {
        let default_value = default_value.into();
        Self {
            id,
            title: title.into(),
            label: label.into(),
            value: default_value.clone(),
            default_value,
            global_selected: true,
            cloud_selected: false,
            kind: PromptKind::Text,
        }
    }
}

/// プロンプトの結果。OK を押したときだけ届く。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptOutcome {
    pub id: u64,
    pub value: String,
    pub scope: VariableScope,
    pub is_cloud: bool,
}

/// 確認ダイアログの内容。
#[derive(Clone, Debug)]
pub struct ConfirmRequest {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub danger: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmOutcome {
    pub id: u64,
    pub confirmed: bool,
}

/// アラート（画面上部の通知バー）の種類。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertLevel {
    #[default]
    Info,
    Success,
    Warn,
}

/// アラート内のボタン。
#[derive(Clone, Debug)]
pub struct AlertAction {
    pub label: String,
    pub command: Option<Command>,
}

/// `components/alerts/alert.jsx` 1 件分。
#[derive(Clone, Debug)]
pub struct Alert {
    pub level: AlertLevel,
    pub message: String,
    pub close_button: bool,
    pub action: Option<AlertAction>,
}

impl Alert {
    pub fn info(message: impl Into<String>) -> Self {
        Self {
            level: AlertLevel::Info,
            message: message.into(),
            close_button: false,
            action: None,
        }
    }

    pub fn warn(message: impl Into<String>) -> Self {
        Self {
            level: AlertLevel::Warn,
            message: message.into(),
            close_button: true,
            action: None,
        }
    }

    pub fn success(message: impl Into<String>) -> Self {
        Self {
            level: AlertLevel::Success,
            message: message.into(),
            close_button: true,
            action: None,
        }
    }
}

/// `components/loader/loader.jsx` の見出し。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderTitle {
    LoadingProject,
    CreatingProject,
}

/// 読み込み中画面。モーダルとは独立して最前面に描く。
#[derive(Clone, Debug)]
pub struct LoaderState {
    pub visible: bool,
    pub title: LoaderTitle,
    pub message: String,
    /// 0.0..=1.0
    pub progress: f32,
    /// `components/loader/loader.css` の `.fullscreen`
    pub fullscreen: bool,
}

impl Default for LoaderState {
    fn default() -> Self {
        Self {
            visible: false,
            title: LoaderTitle::LoadingProject,
            message: String::new(),
            progress: 0.0,
            fullscreen: false,
        }
    }
}

/// ライブラリ 1 つ分の UI 状態。開くたびにリセットする。
#[derive(Clone, Debug)]
pub struct LibraryUiState {
    pub filter_query: String,
    pub selected_tag: String,
    /// React 側の `canDisplay`（1 フレーム待ってからグリッドを出す）。
    pub frames_waited: u8,
    pub can_display: bool,
    pub hovered: Option<usize>,
    pub playing: Option<usize>,
    /// ホバー中に 300ms ごとに切り替わるコマのインデックス。
    pub icon_index: usize,
    /// `ctx.input(|i| i.time)` と同じ時計。
    pub next_rotate_at: f64,
    pub scroll_to_top: bool,
    pub favorites: Vec<String>,
    /// 開いた時点のお気に入り（`library.jsx` の `initialFavorites`）。
    /// 「すべて」表示の先頭セクションはこれを使うので、お気に入りにしても並びが跳ねない。
    pub initial_favorites: Vec<String>,
}

impl Default for LibraryUiState {
    fn default() -> Self {
        Self {
            filter_query: String::new(),
            selected_tag: "all".to_string(),
            frames_waited: 0,
            can_display: false,
            hovered: None,
            playing: None,
            icon_index: 0,
            next_rotate_at: 0.0,
            scroll_to_top: true,
            favorites: Vec::new(),
            initial_favorites: Vec::new(),
        }
    }
}

/// TurboWarp の「詳細設定」モーダルの値。
#[derive(Clone, Debug)]
pub struct SettingsState {
    pub framerate: f32,
    pub interpolation: bool,
    pub high_quality_pen: bool,
    pub warp_timer: bool,
    pub infinite_clones: bool,
    pub remove_fencing: bool,
    pub remove_misc_limits: bool,
    pub disable_compiler: bool,
    pub stage_width: i32,
    pub stage_height: i32,
    /// カスタムステージサイズ入力の編集中テキスト（`BufferedInput` 相当）。
    pub stage_width_text: String,
    pub stage_height_text: String,
    /// 各設定のヘルプ表示状態（`Featured` 4 + `Remove Limits` 3 + `Danger Zone` 2）。
    pub help_open: [bool; 9],
    /// カスタム FPS プロンプトの ID。
    pub pending_framerate_prompt: Option<u64>,
}

impl Default for SettingsState {
    fn default() -> Self {
        // reference/scratch-gui/src/reducers/tw.js の initialState と同じ
        Self {
            framerate: 30.0,
            interpolation: false,
            high_quality_pen: false,
            warp_timer: false,
            infinite_clones: false,
            remove_fencing: false,
            remove_misc_limits: false,
            disable_compiler: false,
            stage_width: 480,
            stage_height: 360,
            stage_width_text: "480".into(),
            stage_height_text: "360".into(),
            help_open: [false; 9],
            pending_framerate_prompt: None,
        }
    }
}

impl SettingsState {
    /// `containers/tw-settings-modal.jsx` の `customStageSizeEnabled`。
    pub fn custom_stage_size_enabled(&self) -> bool {
        self.stage_width != 480 || self.stage_height != 360
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CustomExtensionTab {
    #[default]
    Url,
    File,
    Text,
}

/// `containers/tw-custom-extension-modal.jsx` の入力状態。
#[derive(Clone, Debug)]
pub struct CustomExtensionState {
    pub tab: CustomExtensionTab,
    pub url: String,
    pub text: String,
    pub file_names: Vec<String>,
    /// 読み込んだファイルの `data:` URL（`extensionManager.loadExtensionURL` に渡す）。
    pub file_data_urls: Vec<String>,
    pub unsandboxed: bool,
}

impl Default for CustomExtensionState {
    fn default() -> Self {
        Self {
            tab: CustomExtensionTab::Url,
            url: String::new(),
            text: String::new(),
            file_names: Vec::new(),
            file_data_urls: Vec::new(),
            unsandboxed: false,
        }
    }
}

/// 復元ポイント 1 件。実際の保存データはホスト側が持つ。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RestorePoint {
    pub id: u64,
    pub label: String,
    pub size_bytes: usize,
}

/// `components/tw-restore-point-modal/` の状態。
#[derive(Clone, Debug)]
pub struct RestorePointState {
    pub points: Vec<RestorePoint>,
    pub total_size: usize,
    /// 自動保存の間隔（分）。`0` は「しない」。
    pub interval_minutes: u32,
}

impl Default for RestorePointState {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            total_size: 0,
            interval_minutes: 5,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SoundRecorderState {
    pub ready: bool,
    pub recording: bool,
    pub has_samples: bool,
    pub encoding: bool,
    pub level: f32,
    pub levels: Vec<f32>,
    pub trim_start: f32,
    pub trim_end: f32,
    pub error: Option<String>,
}

/// すべてのオーバーレイの状態。`AppState::modals` に入る。
#[derive(Clone, Debug, Default)]
pub struct Modals {
    stack: Vec<ModalKind>,
    next_request_id: u64,
    /// 開いているライブラリの種類（`stack` と同期）。
    pub library_kind: Option<LibraryKind>,
    pub library: LibraryUiState,
    /// ライブラリを閉じても保持するお気に入り（localStorage の代わりにメモリ保持）。
    pub library_favorites: Vec<String>,
    pub prompt: Option<PromptRequest>,
    prompt_results: Vec<PromptOutcome>,
    pub confirm: Option<ConfirmRequest>,
    confirm_results: Vec<ConfirmOutcome>,
    /// 互換性の確認ダイアログ待ちのライブラリ項目（フィルタ後の index）。
    pub pending_library_select: Option<usize>,
    pub settings: SettingsState,
    pub custom_extension: CustomExtensionState,
    pub alerts: Vec<Alert>,
    pub loader: LoaderState,
    pub invalid_project: Option<String>,
    pub restore_points: RestorePointState,
    pub recorder: SoundRecorderState,
}

impl Modals {
    /// モーダルを開く。既に同じ種類が開いていれば閉じてから開き直す。
    pub fn open(&mut self, kind: ModalKind) {
        self.stack.retain(|k| *k != kind);
        self.stack.push(kind);
    }

    /// ライブラリを開く。検索・タグ・ホバー状態はリセットされる。
    pub fn open_library(&mut self, kind: LibraryKind) {
        self.library = LibraryUiState::default();
        self.library.favorites = self.library_favorites.clone();
        self.library.initial_favorites = self.library_favorites.clone();
        self.library_kind = Some(kind);
        self.open(ModalKind::Library(kind));
    }

    /// 最前面のモーダルを閉じる。Escape キーや × / ← ボタンで呼ぶ。
    pub fn close(&mut self) {
        if let Some(kind) = self.stack.pop() {
            self.on_closed(kind);
        }
    }

    pub fn close_all(&mut self) {
        while let Some(kind) = self.stack.pop() {
            self.on_closed(kind);
        }
    }

    fn on_closed(&mut self, kind: ModalKind) {
        match kind {
            ModalKind::Library(_) => {
                self.library_kind = None;
                self.library_favorites = self.library.favorites.clone();
                self.library = LibraryUiState::default();
            }
            ModalKind::Prompt => self.prompt = None,
            ModalKind::Confirm => self.confirm = None,
            ModalKind::InvalidProject => self.invalid_project = None,
            _ => {}
        }
    }

    pub fn top(&self) -> Option<ModalKind> {
        self.stack.last().copied()
    }

    /// 下から上へ並んだモーダルの一覧（描画用）。
    pub fn stack(&self) -> Vec<ModalKind> {
        self.stack.clone()
    }

    pub fn is_open(&self, kind: ModalKind) -> bool {
        self.stack.contains(&kind)
    }

    pub fn any_modal_open(&self) -> bool {
        !self.stack.is_empty()
    }

    /// 背景の UI が入力を処理してよいか。モーダルかローダーが出ている間は false。
    pub fn blocks_input(&self) -> bool {
        !self.stack.is_empty() || self.loader.visible
    }

    fn request_id(&mut self) -> u64 {
        self.next_request_id += 1;
        self.next_request_id
    }

    /// プロンプトを開き、割り当てた ID を返す。
    pub fn request_prompt(&mut self, mut request: PromptRequest) -> u64 {
        if request.id == 0 {
            request.id = self.request_id();
        }
        let id = request.id;
        self.prompt = Some(request);
        self.open(ModalKind::Prompt);
        id
    }

    /// 完了したプロンプトの結果を 1 件取り出す。
    pub fn take_prompt_result(&mut self) -> Option<PromptOutcome> {
        if self.prompt_results.is_empty() {
            None
        } else {
            Some(self.prompt_results.remove(0))
        }
    }

    /// 指定 ID のプロンプト結果だけを取り出す（他の結果は残す）。
    pub fn take_prompt_result_matching(&mut self, id: u64) -> Option<PromptOutcome> {
        let pos = self.prompt_results.iter().position(|o| o.id == id)?;
        Some(self.prompt_results.remove(pos))
    }

    /// UI 側から結果を積む（rw-gui が使う）。
    pub fn push_prompt_result(&mut self, outcome: PromptOutcome) {
        self.prompt_results.push(outcome);
    }

    /// 確認ダイアログを開き、割り当てた ID を返す。
    pub fn request_confirm(&mut self, mut request: ConfirmRequest) -> u64 {
        if request.id == 0 {
            request.id = self.request_id();
        }
        let id = request.id;
        self.confirm = Some(request);
        self.open(ModalKind::Confirm);
        id
    }

    pub fn take_confirm_result(&mut self) -> Option<ConfirmOutcome> {
        if self.confirm_results.is_empty() {
            None
        } else {
            Some(self.confirm_results.remove(0))
        }
    }

    pub fn push_confirm_result(&mut self, outcome: ConfirmOutcome) {
        self.confirm_results.push(outcome);
    }

    pub fn alert(&mut self, alert: Alert) {
        self.alerts.push(alert);
    }

    pub fn show_loader(&mut self, title: LoaderTitle, message: impl Into<String>, progress: f32) {
        self.loader.visible = true;
        self.loader.title = title;
        self.loader.message = message.into();
        self.loader.progress = progress.clamp(0.0, 1.0);
    }

    pub fn hide_loader(&mut self) {
        self.loader.visible = false;
    }

    /// プロジェクト読み込みエラーを表示する。
    pub fn show_invalid_project(&mut self, message: impl Into<String>) {
        self.invalid_project = Some(message.into());
        self.open(ModalKind::InvalidProject);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_close_library() {
        let mut modals = Modals::default();
        assert!(!modals.any_modal_open());
        modals.open_library(LibraryKind::Sprite);
        assert!(modals.is_open(ModalKind::Library(LibraryKind::Sprite)));
        assert_eq!(modals.library_kind, Some(LibraryKind::Sprite));
        modals.close();
        assert!(!modals.any_modal_open());
        assert_eq!(modals.library_kind, None);
    }

    #[test]
    fn prompt_results_are_matched_by_id() {
        let mut modals = Modals::default();
        let id = modals.request_prompt(PromptRequest::variable(0, "New Variable", "Name"));
        assert_ne!(id, 0);
        assert!(modals.is_open(ModalKind::Prompt));
        modals.push_prompt_result(PromptOutcome {
            id,
            value: "score".into(),
            scope: VariableScope::Global,
            is_cloud: false,
        });
        let outcome = modals.take_prompt_result_matching(id).expect("result");
        assert_eq!(outcome.value, "score");
        assert!(modals.take_prompt_result_matching(id).is_none());
    }

    #[test]
    fn confirm_defaults_to_cancel() {
        let mut modals = Modals::default();
        let id = modals.request_confirm(ConfirmRequest {
            id: 0,
            title: "Are you sure?".into(),
            message: "message".into(),
            confirm_label: "OK".into(),
            danger: true,
        });
        assert!(modals.is_open(ModalKind::Confirm));
        modals.push_confirm_result(ConfirmOutcome {
            id,
            confirmed: false,
        });
        assert_eq!(
            modals.take_confirm_result().map(|r| r.confirmed),
            Some(false)
        );
    }

    #[test]
    fn loader_and_input_blocking() {
        let mut modals = Modals::default();
        modals.show_loader(LoaderTitle::LoadingProject, "Loading project …", 0.5);
        assert!(modals.blocks_input());
        modals.hide_loader();
        assert!(!modals.blocks_input());
    }
}
