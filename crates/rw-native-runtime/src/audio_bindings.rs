//! V8 callbacks for the native scratch-audio adapter.

use rw_native_audio::{
    AudioBackend, DecodedSound, NativeAudioEngine, SoundEffect, VoiceId, decode_audio_or_empty,
};

use crate::isolate::bind_fn;

pub(crate) fn register(
    scope: &mut v8::PinScope<'_, '_, ()>,
    global: v8::Local<v8::ObjectTemplate>,
) {
    bind_fn(scope, global, "__rw_audio_decode_sound", decode_sound);
    bind_fn(scope, global, "__rw_audio_replace_pcm", replace_pcm);
    bind_fn(scope, global, "__rw_audio_unload_sound", unload_sound);
    bind_fn(scope, global, "__rw_audio_play_sound", play_sound);
    bind_fn(scope, global, "__rw_audio_stop_voice", stop_voice);
    bind_fn(
        scope,
        global,
        "__rw_audio_stop_target_sounds",
        stop_target_sounds,
    );
    bind_fn(scope, global, "__rw_audio_stop_all_sounds", stop_all_sounds);
    bind_fn(
        scope,
        global,
        "__rw_audio_set_target_volume",
        set_target_volume,
    );
    bind_fn(
        scope,
        global,
        "__rw_audio_set_target_effect",
        set_target_effect,
    );
    bind_fn(
        scope,
        global,
        "__rw_audio_clear_target_effects",
        clear_target_effects,
    );
    bind_fn(
        scope,
        global,
        "__rw_audio_is_voice_playing",
        is_voice_playing,
    );
    bind_fn(scope, global, "__rw_audio_get_loudness", get_loudness);
    bind_fn(scope, global, "__rw_audio_set_misc_limits", set_misc_limits);
}

pub(crate) fn engine<'a>(scope: &'a v8::PinScope<'_, '_>) -> &'a NativeAudioEngine {
    scope
        .get_slot::<NativeAudioEngine>()
        .expect("NativeAudioEngine slot must be installed")
}

pub(crate) fn engine_mut<'a>(scope: &'a mut v8::PinScope<'_, '_>) -> &'a mut NativeAudioEngine {
    scope
        .get_slot_mut::<NativeAudioEngine>()
        .expect("NativeAudioEngine slot must be installed")
}

pub(crate) fn play_generated(
    audio: &mut NativeAudioEngine,
    target: &str,
    sound: DecodedSound,
) -> Option<VoiceId> {
    if sound.frame_count() == 0 {
        return None;
    }
    // The mixer owns an Arc to the PCM as soon as playback is queued.
    const SOUND_ID: &str = "\0generated";
    audio.register_decoded_sound(SOUND_ID, sound);
    let voice = audio.play_sound(SOUND_ID, target).ok();
    audio.unload_sound(SOUND_ID);
    voice
}

pub(crate) fn return_voice(mut rv: v8::ReturnValue, voice: Option<VoiceId>) {
    if let Some(voice) = voice {
        rv.set_double(voice.0 as f64);
    } else {
        rv.set_null();
    }
}

fn decode_sound(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    let id = args.get(0).to_rust_string_lossy(scope);
    let Ok(view) = v8::Local::<v8::Uint8Array>::try_from(args.get(1)) else {
        return;
    };
    let format = args.get(2);
    let format = format
        .is_string()
        .then(|| format.to_rust_string_lossy(scope));
    let mut bytes = vec![0; view.byte_length()];
    view.copy_contents(&mut bytes);
    let audio = engine_mut(scope);
    // Like scratch-audio AudioEngine.js:154-199, keep an empty buffer for undecodable assets.
    let sound = decode_audio_or_empty(&bytes, format.as_deref(), audio.sample_rate());
    let meta = audio.register_decoded_sound(&id, sound);
    let values = [
        v8::Number::new(scope, meta.sample_rate.into()).into(),
        v8::Number::new(scope, meta.channels.into()).into(),
        v8::Number::new(scope, meta.frame_count as f64).into(),
        v8::Number::new(scope, meta.duration_secs).into(),
    ];
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

fn unload_sound(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let id = args.get(0).to_rust_string_lossy(scope);
    engine_mut(scope).unload_sound(&id);
}

fn replace_pcm(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    let id = args.get(0).to_rust_string_lossy(scope);
    let rate = args.get(1).uint32_value(scope).unwrap_or_default();
    let channels = args.get(2).uint32_value(scope).unwrap_or_default();
    let Ok(view) = v8::Local::<v8::Float32Array>::try_from(args.get(3)) else {
        return;
    };
    if rate == 0 || !matches!(channels, 1 | 2) {
        return;
    }
    let mut bytes = vec![0; view.byte_length()];
    view.copy_contents(&mut bytes);
    let samples = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_ne_bytes)
        .collect();
    engine_mut(scope).register_decoded_sound(&id, DecodedSound::new(rate, channels as u16, samples));
    rv.set_bool(true);
}

fn play_sound(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    rv: v8::ReturnValue,
) {
    let id = args.get(0).to_rust_string_lossy(scope);
    let target = args.get(1).to_rust_string_lossy(scope);
    let voice = engine_mut(scope).play_sound(&id, &target).ok();
    return_voice(rv, voice);
}

fn stop_voice(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let voice = VoiceId(args.get(0).number_value(scope).unwrap_or_default() as u64);
    engine_mut(scope).stop_voice(voice);
}

fn stop_target_sounds(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let target = args.get(0).to_rust_string_lossy(scope);
    engine_mut(scope).stop_target_sounds(&target);
}

fn stop_all_sounds(
    scope: &mut v8::PinScope<'_, '_>,
    _args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    engine_mut(scope).stop_all_sounds();
}

fn set_target_volume(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let target = args.get(0).to_rust_string_lossy(scope);
    let volume = args.get(1).number_value(scope).unwrap_or_default() as f32;
    engine_mut(scope).set_target_volume(&target, volume);
}

fn set_target_effect(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let target = args.get(0).to_rust_string_lossy(scope);
    let effect = match args.get(1).to_rust_string_lossy(scope).as_str() {
        "pitch" => SoundEffect::Pitch,
        "pan" => SoundEffect::Pan,
        _ => return,
    };
    let value = args.get(2).number_value(scope).unwrap_or_default() as f32;
    // NativeAudioEngine applies 2^(pitch / 10 / 12) and equal-power pan per voice.
    // scratch-audio src/effects/PitchEffect.js:96-100 and PanEffect.js:61-67.
    engine_mut(scope).set_target_effect(&target, effect, value);
}

fn clear_target_effects(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let target = args.get(0).to_rust_string_lossy(scope);
    engine_mut(scope).clear_target_effects(&target);
}

fn is_voice_playing(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    let voice = VoiceId(args.get(0).number_value(scope).unwrap_or_default() as u64);
    rv.set_bool(engine(scope).is_voice_playing(voice));
}

fn get_loudness(
    scope: &mut v8::PinScope<'_, '_>,
    _args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    rv.set_double(engine(scope).get_loudness().into());
}

fn set_misc_limits(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments,
    _rv: v8::ReturnValue,
) {
    let enabled = args.get(0).boolean_value(scope);
    engine_mut(scope).set_misc_limits(enabled);
}
