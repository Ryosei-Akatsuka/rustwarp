//! エディタ全体で共有する状態と、ランタイム（scratch-vm）とのやり取りに使う型。
//! UI フレームワークに依存しない。

use serde::{Deserialize, Serialize};

pub mod modals;

pub use modals::*;

pub type TargetId = String;

/// エディタ中央のタブ。TurboWarp の「コード / コスチューム / 音」。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EditorTab {
    #[default]
    Code,
    Costumes,
    Sounds,
}

/// ステージの表示サイズ。TurboWarp の stage size toggle と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StageSizeMode {
    Small,
    #[default]
    Large,
    /// ステージを原寸で表示する（`STAGE_SIZE_MODES.full`）
    Full,
    /// 幅が足りないときに `Full` が解決される表示サイズ。トグルからは選ばない
    Constrained,
}

/// プロジェクトのステージ解像度（`state.scratchGui.customStageSize`）。既定は 480x360。
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct StageSize {
    pub width: f32,
    pub height: f32,
}

impl Default for StageSize {
    fn default() -> Self {
        Self { width: 480.0, height: 360.0 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Costume {
    pub name: String,
    pub asset_id: String,
    pub data_format: String,
    pub bitmap_resolution: f64,
    pub rotation_center_x: f64,
    pub rotation_center_y: f64,
    /// scratch-vm の `costume.size`（ピクセル単位の [幅, 高さ]）。
    /// アセット一覧の「W x H」表示に使う。古いランタイムは送らないので Option。
    #[serde(default)]
    pub size: Option<[f64; 2]>,
}

/// A font listed by the TurboWarp project's font manager.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CostumeFont {
    pub name: String,
    pub family: String,
    pub data: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sound {
    pub name: String,
    pub asset_id: String,
    pub data_format: String,
    pub rate: u32,
    pub sample_count: u32,
}

/// scratch-vm の RenderedTarget を UI 向けに写したもの。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Target {
    pub id: TargetId,
    pub name: String,
    pub is_stage: bool,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub direction: f64,
    pub visible: bool,
    pub draggable: bool,
    pub rotation_style: String,
    pub current_costume: usize,
    pub costumes: Vec<Costume>,
    pub sounds: Vec<Sound>,
}

/// UI 側からランタイムへ送る操作。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    GreenFlag,
    StopAll,
    SetEditingTarget { id: TargetId },
    LoadProject { bytes: Vec<u8> },
    LoadProjectUrl {
        url: String,
    },
    LoadProjectId {
        id: String,
    },
    SaveProject,
    SetTurboMode { enabled: bool },
    SetFramerate { fps: u32 },
    SetInterpolation { enabled: bool },
    SetHighQualityPen {
        enabled: bool,
    },
    SetStageSize {
        width: u32,
        height: u32,
    },
    GetToolbox {
        target: Option<TargetId>,
    },
    GetCostumeAsset {
        target: TargetId,
        index: usize,
    },
    GetCostumeThumbnail {
        target: TargetId,
        index: usize,
    },
    GetSoundSamples {
        target: TargetId,
        index: usize,
    },
    /// scratch-blocks が VM に送るワークスペースイベントと同じ JSON を渡す
    BlockEvent { json: String },
    /// 上に当てはまらない操作。JS 側でメソッド名と引数を解釈する
    Raw { method: String, args_json: String },
}

/// ランタイムから UI に届く通知。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    ProjectLoaded,
    ProjectChanged,
    CostumeFontsChanged { fonts: Vec<CostumeFont> },
    TargetsUpdate { targets: Vec<Target>, editing_target: Option<TargetId> },
    WorkspaceUpdate { target: TargetId, xml: String },
    RunningChanged { running: bool },
    TurboModeChanged { enabled: bool },
    FramerateChanged {
        fps: f64,
    },
    InterpolationChanged {
        enabled: bool,
    },
    HighQualityPenChanged {
        enabled: bool,
    },
    StageSizeChanged {
        width: u32,
        height: u32,
    },
    CompilerOptionsChanged {
        enabled: bool,
        warp_timer: bool,
    },
    RuntimeOptionsChanged {
        fencing: bool,
        misc_limits: bool,
        max_clones: Option<f64>,
    },
    ToolboxUpdate {
        target: Option<TargetId>,
        xml: String,
        blocks_json: String,
    },
    ExtensionAdded {
        id: String,
        category_json: String,
    },
    BlocksInfoUpdate {
        id: String,
        category_json: String,
    },
    MonitorsUpdate {
        monitors_json: String,
    },
    ScriptGlow {
        id: String,
        active: bool,
    },
    BlockGlow {
        id: String,
        active: bool,
    },
    VisualReport {
        id: String,
        value: String,
    },
    CostumeAsset {
        target: TargetId,
        index: usize,
        asset_id: String,
        data_url: String,
    },
    CostumeThumbnail {
        target: TargetId,
        index: usize,
        png: Vec<u8>,
    },
    SoundSamples {
        target: TargetId,
        index: usize,
        asset_id: String,
        sample_rate: u32,
        channels: Vec<Vec<f32>>,
    },
    ProjectSaved { bytes: Vec<u8> },
    Error { message: String },
    /// サウンド編集用の PCM データ。`getSoundBuffer` 要求への応答。
    /// samples はモノラル（scratch-vm の AudioBuffer の 0 チャンネル）。
    SoundData {
        target: TargetId,
        index: usize,
        name: String,
        samples: Vec<f32>,
        rate: u32,
        /// AudioBuffer.numberOfChannels（1 = モノラル、2 = ステレオ）
        channels: u32,
        /// サウンドアセットのバイト数（WAV ファイル全体）
        size: usize,
    },
}

/// エディタの状態。各 UI モジュールはこれを読み書きする。
#[derive(Default)]
pub struct AppState {
    pub tab: EditorTab,
    pub stage_size: StageSizeMode,
    /// プロジェクトのステージ解像度。ステージの表示倍率の計算に使う。
    pub custom_stage_size: StageSize,
    pub fullscreen: bool,
    pub project_title: String,
    pub running: bool,
    pub turbo: bool,
    pub targets: Vec<Target>,
    pub editing_target: Option<TargetId>,
    /// ステージ（scratch-render の canvas）を置く領域。論理ピクセル、ウィンドウ左上原点。
    /// rw-app が毎フレーム書き込み、rw-bridge が DOM の canvas 位置に反映する。
    pub stage_rect: Option<[f32; 4]>,
    /// サムネイルの PNG バイト列。`(target id, costume index)` をキーにする。
    /// `Event::CostumeThumbnail` で届いたものを保持し、rw-gui がテクスチャにする。
    pub costume_thumbnails: std::collections::HashMap<(TargetId, usize), Vec<u8>>,
    /// モーダル・ライブラリ・ローダー・アラートの状態。描画は `rw_gui::modals`。
    /// 他のクレートは `state.modals.open(..)` などで開くだけでよい。
    pub modals: Modals,
}

impl AppState {
    pub fn editing(&self) -> Option<&Target> {
        let id = self.editing_target.as_ref()?;
        self.targets.iter().find(|t| &t.id == id)
    }

    /// ランタイムからの通知を状態に反映する。UI 固有の処理は各モジュールで行う。
    pub fn apply(&mut self, ev: &Event) {
        match ev {
            Event::TargetsUpdate { targets, editing_target } => {
                self.targets = targets.clone();
                self.editing_target = editing_target.clone();
            }
            Event::RunningChanged { running } => self.running = *running,
            Event::TurboModeChanged { enabled } => self.turbo = *enabled,
            Event::CostumeThumbnail { target, index, png } => {
                self.costume_thumbnails.insert((target.clone(), *index), png.clone());
            }
            _ => {}
        }
    }
}
