//! Exercise the native audio and extension bindings through TurboWarp scratch-vm.

use std::cell::RefCell;
use std::rc::Rc;

use rw_bridge::Runtime;
use rw_core::{Command, Event};
use rw_native_audio::{AudioBackend, LoudnessSource, VoiceId};
use rw_native_extensions::{
    MockTranslateProvider, MockVideoFrameProvider, SpeechProvider, SpeechRequest, SpeechResult,
    VideoFrame, VideoState,
};
use rw_native_runtime::NativeRuntime;
use rw_native_runtime::sb3::{BLANK_SVG, BLANK_SVG_MD5, build_sb3_zip};
use serde_json::{Value, json};

const RATE: u32 = 44_100;
const SOUND_ASSET: &str = "11111111111111111111111111111111";

fn block(
    opcode: &str,
    parent: Option<&str>,
    next: Option<&str>,
    inputs: Value,
    fields: Value,
) -> Value {
    json!({
        "opcode": opcode, "next": next, "parent": parent, "inputs": inputs, "fields": fields,
        "shadow": false, "topLevel": parent.is_none(), "x": 0, "y": 0,
    })
}

fn project(blocks: Value, extensions: &[&str], sound: Option<&[u8]>) -> Vec<u8> {
    let svg_name = format!("{BLANK_SVG_MD5}.svg");
    let sound_name = format!("{SOUND_ASSET}.wav");
    let sounds = sound.map_or_else(
        || json!([]),
        |_| {
            json!([{
                "assetId": SOUND_ASSET, "name": "Test", "dataFormat": "wav", "md5ext": sound_name,
            }])
        },
    );
    let project_json = json!({
        "targets": [{
            "isStage": true, "name": "Stage",
            "variables": {"sequence": ["sequence", 0]}, "lists": {}, "broadcasts": {},
            "blocks": blocks, "comments": {}, "currentCostume": 0,
            "costumes": [{
                "name": "backdrop", "assetId": BLANK_SVG_MD5, "md5ext": svg_name,
                "dataFormat": "svg", "rotationCenterX": 1, "rotationCenterY": 1
            }],
            "sounds": sounds, "volume": 100, "layerOrder": 0, "tempo": 60,
            "videoTransparency": 50, "videoState": "off", "textToSpeechLanguage": null
        }],
        "monitors": [], "extensions": extensions, "meta": {"semver": "3.0.0"}
    })
    .to_string();
    let mut entries = vec![
        ("project.json", project_json.as_bytes()),
        (&svg_name, BLANK_SVG.as_bytes()),
    ];
    if let Some(sound) = sound {
        entries.push((&sound_name, sound));
    }
    build_sb3_zip(&entries)
}

fn test_wav(frames: u32) -> Vec<u8> {
    let data_len = frames * 2;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + data_len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes()); // bytes per frame
    wav.extend(16u16.to_le_bytes()); // bits per sample
    wav.extend(b"data");
    wav.extend(data_len.to_le_bytes());
    for i in 0..frames {
        let sample = 8192 + (i % 128) as i16 * 64;
        wav.extend(sample.to_le_bytes());
    }
    wav
}

#[test]
fn sb3_sound_uses_native_decode_pitch_pan_and_completion() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    let frames = 4096;
    let wav = test_wav(frames);
    let blocks = json!({
        "flag": block("event_whenflagclicked", None, Some("start"), json!({}), json!({})),
        "start": block("sound_play", Some("flag"), Some("pitch"),
            json!({"SOUND_MENU": [1, [10, "Test"]]}), json!({})),
        "pitch": block("sound_seteffectto", Some("start"), Some("pan"),
            json!({"VALUE": [1, [4, "120"]]}), json!({"EFFECT": ["PITCH", null]})),
        "pan": block("sound_seteffectto", Some("pitch"), None,
            json!({"VALUE": [1, [4, "-100"]]}), json!({"EFFECT": ["PAN", null]})),
    });
    rt.load_project_sync(&project(blocks, &[], Some(&wav)))
        .unwrap();
    let target = rt.eval_json("runtime.getTargetForStage().id").unwrap();
    let target = target.as_str().unwrap();
    assert_eq!(
        rt.eval_json("runtime.getTargetForStage().sprite.sounds[0].sampleCount")
            .unwrap(),
        frames,
    );
    rt.send(Command::GreenFlag);
    for _ in 0..4 {
        rt.step().unwrap();
    }
    let voice = rt
        .eval_json(
            r#"(() => {
        const {sprite} = runtime.getTargetForStage();
        return sprite.soundBank.getSoundPlayer(sprite.sounds[0].soundId).voiceId;
    })()"#,
        )
        .unwrap();
    let voice = VoiceId(voice.as_u64().unwrap());
    assert!(rt.audio_engine().is_voice_playing(voice));
    let state = rt.audio_engine().target_state(target);
    assert_eq!((state.pitch, state.pan), (120.0, -100.0));

    // One octave up consumes two source frames per output frame.
    let mut stereo = vec![0.0; frames as usize];
    rt.audio_engine_mut().render_frames(&mut stereo);
    assert!((stereo[0] - 0.25).abs() < 1e-6);
    assert!((stereo[2] - 8320.0 / 32768.0).abs() < 1e-6);
    assert!(
        stereo
            .iter()
            .skip(1)
            .step_by(2)
            .all(|right| right.abs() < 1e-6)
    );
    assert!(!rt.audio_engine().is_voice_playing(voice));
    rt.step().unwrap();
    assert_eq!(rt.eval_json("runtime.audioEngine.voices.size").unwrap(), 0);

    // Once playback starts, the Scratch wait must stay pending until the mixer completes.
    rt.eval_json(
        r#"(() => {
        const target = runtime.getTargetForStage();
        const play = runtime.getOpcodeFunction('sound_playuntildone');
        play({SOUND_MENU: 'Test'}, {target}).then(() => { globalThis.waitedForSound = true; });
    })()"#,
    )
    .unwrap();
    assert_eq!(
        rt.eval_json("globalThis.waitedForSound").unwrap(),
        Value::Null
    );
    rt.audio_engine_mut().render_frames(&mut stereo);
    rt.step().unwrap();
    assert_eq!(rt.eval_json("globalThis.waitedForSound").unwrap(), true);

    struct Meter;
    impl LoudnessSource for Meter {
        fn loudness(&self) -> f32 {
            42.0
        }
    }
    rt.audio_engine_mut()
        .set_loudness_source(std::sync::Arc::new(Meter));
    assert_eq!(
        rt.eval_json("runtime.getOpcodeFunction('sensing_loudness')()")
            .unwrap(),
        42
    );
}

#[test]
fn scratch_music_note_and_drum_reach_native_mixer() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    let blocks = json!({
        "flag": block("event_whenflagclicked", None, Some("instrument"), json!({}), json!({})),
        "instrument": block("music_setInstrument", Some("flag"), Some("note"),
            json!({"INSTRUMENT": [1, [4, "5"]]}), json!({})),
        "note": block("music_playNoteForBeats", Some("instrument"), None,
            json!({"NOTE": [1, [4, "69"]], "BEATS": [1, [4, "0.25"]]}), json!({})),
    });
    rt.load_project_sync(&project(blocks, &["music"], None))
        .unwrap();
    rt.send(Command::GreenFlag);
    rt.step().unwrap();
    let target = rt.eval_json("runtime.getTargetForStage().id").unwrap();
    assert_eq!(
        rt.extensions()
            .music
            .instrument_for(target.as_str().unwrap()),
        5
    );
    let mut stereo = vec![0.0; 4096];
    rt.audio_engine_mut().render_frames(&mut stereo);
    assert!(
        stereo.iter().any(|s| s.abs() > 1e-3),
        "note produced silence"
    );

    rt.send(Command::StopAll);
    rt.eval_json(r#"(() => {
        const drum = runtime.getOpcodeFunction('music_playDrumForBeats');
        drum({DRUM: 1, BEATS: 0}, {target: runtime.getTargetForStage(), stackFrame: {}, yield() {}});
    })()"#).unwrap();
    rt.audio_engine_mut().render_frames(&mut stereo);
    assert!(
        stereo.iter().any(|s| s.abs() > 1e-3),
        "drum produced silence"
    );
    rt.send(Command::StopAll);
    rt.audio_engine_mut().render_frames(&mut stereo);
    assert!(stereo.iter().all(|s| *s == 0.0));
}

#[test]
fn makey_keys_translate_and_speech_round_trip_through_vm_primitives() {
    struct SpeechRecorder(Rc<RefCell<Vec<SpeechRequest>>>);
    impl SpeechProvider for SpeechRecorder {
        fn speak(&mut self, request: &SpeechRequest) -> Result<SpeechResult, String> {
            self.0.borrow_mut().push(request.clone());
            Ok(SpeechResult {
                audio_bytes: test_wav(256),
                playback_rate: request.playback_rate,
                volume_percent: request.volume_percent,
            })
        }

        fn stop_all(&mut self) {}
    }

    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    let mut translator = MockTranslateProvider::new();
    translator.insert("ja", "hello", "こんにちは");
    rt.set_translate_provider(Some(Box::new(translator)));
    let speech = Rc::new(RefCell::new(Vec::new()));
    rt.set_speech_provider(Some(Box::new(SpeechRecorder(Rc::clone(&speech)))));
    let blocks = json!({
        "hat": block("makeymakey_whenCodePressed", None, Some("mark"),
            json!({"SEQUENCE": [1, [10, "up down left right"]]}), json!({})),
        "mark": block("data_setvariableto", Some("hat"), None,
            json!({"VALUE": [1, [4, "1"]]}), json!({"VARIABLE": ["sequence", "sequence"]})),
        "translate": block("translate_getTranslate", None, None, json!({}), json!({})),
        "speak": block("text2speech_speakAndWait", None, None, json!({}), json!({})),
    });
    rt.load_project_sync(&project(
        blocks,
        &["makeymakey", "translate", "text2speech"],
        None,
    ))
    .unwrap();

    rt.step().unwrap(); // evaluate the hat once to register its sequence
    assert_eq!(rt.get_variable(None, "sequence").unwrap(), 0);
    for key in ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"] {
        rt.send_raw("keyDown", json!([key]));
        rt.send_raw("keyUp", json!([key]));
    }
    rt.step().unwrap();
    assert_eq!(rt.get_variable(None, "sequence").unwrap(), 1);

    let result = rt.eval_json(r#"(() => {
        const target = runtime.getTargetForStage();
        const primitive = name => runtime.getOpcodeFunction(name);
        const translated = primitive('translate_getTranslate')({WORDS: 'hello', LANGUAGE: 'Japanese'});
        primitive('text2speech_setLanguage')({LANGUAGE: 'Japanese'});
        primitive('text2speech_setVoice')({VOICE: 'KITTEN'}, {target});
        primitive('text2speech_speakAndWait')({WORDS: 'hello world'}, {target});
        return {translated, request: __rw_ext_tts_prepare(target.id, 'hello world')};
    })()"#).unwrap();
    assert_eq!(result["translated"], "こんにちは");
    assert_eq!(result["request"]["text"], "meow meow");
    assert_eq!(result["request"]["speech_synth_locale"], "en-US");
    let request: SpeechRequest = serde_json::from_value(result["request"].clone()).unwrap();
    assert_eq!(request, speech.borrow()[0]);
    assert_eq!(rt.extensions().text2speech.current_language_id(), "ja");
    let mut stereo = [0.0; 32];
    rt.audio_engine_mut().render_frames(&mut stereo);
    assert!(
        stereo.iter().any(|s| s.abs() > 1e-3),
        "speech produced silence"
    );
}

#[test]
fn video_sensing_reads_native_frames_and_state() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    let frame = VideoFrame::new(32, 24, vec![0; 32 * 24 * 4]).unwrap();
    rt.set_video_frame_provider(Some(Box::new(MockVideoFrameProvider::new(vec![
        frame.clone(),
        frame,
    ]))));
    let blocks = json!({
        "video": block("videoSensing_videoOn", None, None, json!({}), json!({})),
    });
    rt.load_project_sync(&project(blocks, &["videoSensing"], None))
        .unwrap();
    let result = rt
        .eval_json(
            r#"(() => {
        const primitive = name => runtime.getOpcodeFunction(name);
        primitive('videoSensing_videoToggle')({VIDEO_STATE: 'on-flipped'});
        primitive('videoSensing_setVideoTransparency')({TRANSPARENCY: 75});
        __rw_ext_video_poll(0);
        __rw_ext_video_poll(34);
        return primitive('videoSensing_videoOn')(
            {ATTRIBUTE: 'motion', SUBJECT: 'Stage'}, {target: runtime.getTargetForStage()}
        );
    })()"#,
        )
        .unwrap();
    assert_eq!(result, 0);
    let video = &rt.extensions().video_sensing;
    assert_eq!(video.detector().frame_number(), 2);
    assert_eq!(video.video_state(), VideoState::OnFlipped);
    assert_eq!(video.transparency(), 75.0);
}

#[test]
fn camera_preview_mirrors_and_uses_the_stage_ghost_setting() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    rt.load_project_sync(&project(json!({}), &["videoSensing"], None)).unwrap();
    let pixel = |rt: &mut NativeRuntime| {
        let rgba = rt.render_stage_rgba();
        let offset = (180 * 480 + 120) * 4;
        [rgba[offset], rgba[offset + 1], rgba[offset + 2], rgba[offset + 3]]
    };
    let backdrop = pixel(&mut rt);
    // Fake frames use the same 480×360 dimensions as the desktop provider.
    let stripe = [255, 0, 0, 255].repeat(240).into_iter()
        .chain([0, 0, 255, 255].repeat(240)).collect::<Vec<_>>();
    let frame = VideoFrame::new(480, 360, stripe.repeat(360)).unwrap();
    rt.set_video_frame_provider(Some(Box::new(MockVideoFrameProvider::new(vec![
        frame.clone(), frame,
    ]))));

    rt.eval_json("(__rw_ext_video_state('on'), __rw_ext_video_transparency(0), __rw_ext_video_poll(0))").unwrap();
    assert_eq!(pixel(&mut rt), [0, 0, 255, 255]);
    rt.eval_json("(__rw_ext_video_state('on-flipped'), __rw_ext_video_poll(34))").unwrap();
    assert_eq!(pixel(&mut rt), [255, 0, 0, 255]);
    rt.eval_json("__rw_ext_video_transparency(100)").unwrap();
    assert_eq!(pixel(&mut rt), backdrop);
    rt.eval_json("__rw_ext_video_state('off')").unwrap();
    assert_eq!(pixel(&mut rt), backdrop);
}

#[test]
fn a_recorded_wav_is_added_to_the_target_and_round_trips_in_the_project() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    rt.load_project_sync(&project(json!({}), &[], None)).unwrap();
    let target = rt.eval_json("runtime.getTargetForStage().id").unwrap();
    let wav = test_wav(32);
    rt.add_recorded_sound(target.as_str().unwrap(), "recording1", RATE, 32, wav.clone()).unwrap();
    assert!(rt.poll().iter().any(|event| matches!(event,
        Event::SoundRecorderEncoded { name, wav: bytes } if name == "recording1" && bytes == &wav
    )));
    rt.send(Command::SaveProject);
    let archive = rt.poll().into_iter().find_map(|event| match event {
        Event::ProjectSaved { bytes } => Some(bytes),
        _ => None,
    }).expect("saved .sb3");
    rt.load_project_sync(&archive).unwrap();
    assert_eq!(rt.eval_json("runtime.getTargetForStage().getSounds().map(sound => [sound.name, sound.sampleCount])").unwrap(),
        json!([["recording1", 32]]));
}

#[test]
fn missing_native_providers_return_without_leaving_waiting_scripts() {
    let mut rt = NativeRuntime::new_headless(RATE).unwrap();
    let blocks = json!({
        "translate": block("translate_getTranslate", None, None, json!({}), json!({})),
        "speak": block("text2speech_speakAndWait", None, None, json!({}), json!({})),
        "video": block("videoSensing_videoOn", None, None, json!({}), json!({})),
    });
    rt.load_project_sync(&project(
        blocks,
        &["translate", "text2speech", "videoSensing"],
        None,
    ))
    .unwrap();
    rt.poll();
    let result = rt.eval_json(r#"(() => {
        const target = runtime.getTargetForStage();
        const get = opcode => runtime.getOpcodeFunction(opcode);
        get('text2speech_speakAndWait')({WORDS: 'Hello'}, {target});
        const translate = get('translate_getTranslate');
        const translated = translate({WORDS: 'Hello', LANGUAGE: 'fr'});
        translate({WORDS: 'Again', LANGUAGE: 'fr'});
        const motion = get('videoSensing_videoOn')({ATTRIBUTE: 'motion', SUBJECT: 'Stage'}, {target});
        return [translated, motion, runtime.audioEngine.voices.size];
    })()"#).unwrap();
    assert_eq!(result, json!(["Hello", -1, 0]));
    let warnings: Vec<_> = rt
        .poll()
        .into_iter()
        .filter_map(|event| match event {
            rw_core::Event::Error {
                operation: Some(op),
                message,
            } if message.contains("unavailable") => Some(op),
            _ => None,
        })
        .collect();
    assert_eq!(warnings, ["text2speech", "translate", "videoSensing"]);
}
