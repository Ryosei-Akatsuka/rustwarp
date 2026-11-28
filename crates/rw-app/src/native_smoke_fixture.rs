// SPDX-License-Identifier: GPL-3.0-only

use rw_host_core::Sb3Project;
use rw_native_runtime::sb3::build_pen_motion_sb3;
use serde_json::{Value, json};

pub(crate) const SAMPLE_RATE: u32 = 8_000;
pub(crate) const SOUND_FRAMES: u32 = SAMPLE_RATE / 4;

// An opaque 8x8 purple PNG.
const BITMAP_ID: &str = "9915879f2ea1ebd36bdd473cd1d32da7";
const SOUND_ID: &str = "9ec6b7a357a644e18f84d0f16d12da47";
const BITMAP: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 6, 0,
    0, 0, 196, 15, 190, 139, 0, 0, 0, 19, 73, 68, 65, 84, 120, 156, 99, 216, 34, 119, 253, 63, 62,
    204, 48, 50, 20, 0, 0, 122, 225, 170, 1, 217, 69, 249, 131, 0, 0, 0, 0, 73, 69, 78, 68, 174,
    66, 96, 130,
];

fn test_wav() -> Vec<u8> {
    let data_len = SOUND_FRAMES * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data_len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((SAMPLE_RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes()); // bytes per frame
    wav.extend(16u16.to_le_bytes()); // bits per sample
    wav.extend(b"data");
    wav.extend(data_len.to_le_bytes());
    for i in 0..SOUND_FRAMES {
        let phase = (f64::from(i) / f64::from(SAMPLE_RATE)) * 440.0 * std::f64::consts::TAU;
        wav.extend(((phase.sin() * 4096.0) as i16).to_le_bytes());
    }
    wav
}

fn block(opcode: &str, parent: &str, next: Option<&str>, inputs: Value) -> Value {
    json!({"opcode": opcode, "parent": parent, "next": next, "inputs": inputs,
        "fields": {}, "shadow": false, "topLevel": false})
}

pub(crate) fn build() -> Result<Vec<u8>, String> {
    let mut project =
        Sb3Project::from_zip_bytes(&build_pen_motion_sb3()).map_err(|e| e.to_string())?;
    let sound_name = format!("{SOUND_ID}.wav");
    let bitmap_name = format!("{BITMAP_ID}.png");
    project.assets.insert(sound_name.clone(), test_wav());
    project.assets.insert(bitmap_name.clone(), BITMAP.to_vec());
    let sprite = &mut project.project_json["targets"][1];
    let blocks = &mut sprite["blocks"];
    blocks["pen_up"]["next"] = json!("say");
    blocks["say"] = block(
        "looks_say",
        "pen_up",
        Some("play"),
        json!({"MESSAGE": [1, [10, "Hello <Scratch>!"]]}),
    );
    blocks["play"] = block(
        "sound_play",
        "say",
        Some("loop"),
        json!({"SOUND_MENU": [1, "sound-menu"]}),
    );
    blocks["sound-menu"] = json!({"opcode": "sound_sounds_menu", "parent": "play", "next": null,
        "inputs": {}, "fields": {"SOUND_MENU": ["Tone", null]}, "shadow": true, "topLevel": false});
    blocks["loop"] = block("control_forever", "play", None, json!({}));
    sprite["sounds"] =
        json!([{"assetId": SOUND_ID, "name": "Tone", "dataFormat": "wav", "md5ext": sound_name}]);
    sprite["costumes"][0] = json!({
        "assetId": BITMAP_ID, "name": "Square", "dataFormat": "png", "md5ext": bitmap_name,
        "bitmapResolution": 1, "rotationCenterX": 4, "rotationCenterY": 4
    });
    project.project_json["targets"][0]["variables"] = json!({"score": ["score", 42]});
    project.project_json["monitors"] = json!([{"id": "score", "opcode": "data_variable",
        "mode": "default", "params": {"VARIABLE": "score"}, "visible": true, "value": 0,
        "x": 5, "y": 5, "width": 0, "height": 0}]);
    project.to_zip_bytes().map_err(|e| e.to_string())
}
