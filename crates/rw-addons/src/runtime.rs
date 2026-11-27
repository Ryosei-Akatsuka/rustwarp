use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RuntimeState {
    pub generation: u32,
    pub paused: bool,
    pub volume: f32,
    pub clones: u32,
    pub block_count: u32,
    pub executing_blocks: Vec<String>,
    pub fullscreen_exit: u32,
    pub max_clones: Option<u32>,
    pub mouse: [f64; 2],
    pub debugger: Vec<DebuggerEntry>,
    pub gamepad: GamepadState,
}

#[derive(Deserialize)]
pub struct DebuggerEntry {
    pub kind: String,
    pub message: String,
    pub target: String,
    pub block: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct GamepadState {
    pub connected: bool,
    pub stored: bool,
    pub controllers: Vec<Controller>,
    pub cursor: Option<GamepadCursor>,
}

#[derive(Deserialize)]
pub struct GamepadCursor {
    pub x: f32,
    pub y: f32,
    pub down: bool,
}

#[derive(Deserialize)]
pub struct Controller {
    pub id: String,
    pub buttons: Vec<Mapping>,
    pub axes: Vec<Mapping>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Mapping {
    #[serde(rename = "type")]
    pub kind: String,
    pub high: Option<String>,
    pub low: Option<String>,
    pub dead_zone: f32,
    pub sensitivity: f32,
    pub button: u32,
}

impl Default for Mapping {
    fn default() -> Self {
        Self {
            kind: "key".to_owned(),
            high: None,
            low: None,
            dead_zone: 0.5,
            sensitivity: 0.6,
            button: 0,
        }
    }
}
