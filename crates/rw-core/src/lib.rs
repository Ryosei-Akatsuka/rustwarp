//! エディタ全体で共有する状態と、ランタイム（scratch-vm）とのやり取りに使う型。
//! UI フレームワークに依存しない。

use serde::{Deserialize, Serialize};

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
    /// TurboWarp 独自の「ステージを大きく」モードはなく、全画面は別フラグで扱う
    Constrained,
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
    SaveProject,
    SetTurboMode { enabled: bool },
    SetFramerate { fps: u32 },
    SetInterpolation { enabled: bool },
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
    TargetsUpdate { targets: Vec<Target>, editing_target: Option<TargetId> },
    WorkspaceUpdate { target: TargetId, xml: String },
    RunningChanged { running: bool },
    TurboModeChanged { enabled: bool },
    ProjectSaved { bytes: Vec<u8> },
    /// コスチューム（または背景）のサムネイル。PNG のバイト列。
    /// `Command::Raw { method: "getCostumeThumbnail" }` への応答。
    CostumeThumbnail { target: TargetId, index: usize, png: Vec<u8> },
    Error { message: String },
}

/// エディタの状態。各 UI モジュールはこれを読み書きする。
#[derive(Default)]
pub struct AppState {
    pub tab: EditorTab,
    pub stage_size: StageSizeMode,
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
