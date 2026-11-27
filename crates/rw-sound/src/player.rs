//! `lib/audio/audio-buffer-player.js` 相当の再生。
//!
//! wasm32 では WebAudio の AudioContext で鳴らす。native では音は出さず、
//! プレイヘッドの進行だけをシミュレートする（UI 開発用）。

use crate::audio::AudioBuffer;

#[cfg(target_arch = "wasm32")]
struct WebAudio {
    _context: web_sys::AudioContext,
    source: web_sys::AudioBufferSourceNode,
}

struct Playback {
    started_ms: f64,
    buffer_duration: f64,
    trim_start: f32,
    trim_end: f32,
    #[cfg(target_arch = "wasm32")]
    audio: Option<WebAudio>,
}

/// 再生状態。`poll` を毎フレーム呼ぶ。
#[derive(Default)]
pub struct Player {
    playback: Option<Playback>,
}

impl Player {
    /// `AudioBufferPlayer.play(trimStart, trimEnd, ...)`。
    /// `trim_start`/`trim_end` は 0..1、`trim_end > trim_start` を前提とする。
    pub fn play(&mut self, buffer: &AudioBuffer, trim_start: f32, trim_end: f32) {
        self.stop();
        let buffer_duration = buffer.duration();
        if buffer_duration <= 0.0 || buffer.samples.is_empty() {
            return;
        }
        let trim_start = trim_start.clamp(0.0, 1.0);
        let trim_end = trim_end.clamp(0.0, 1.0);
        if trim_end <= trim_start {
            return;
        }

        #[cfg(target_arch = "wasm32")]
        let audio = start_webaudio(buffer, trim_start, trim_end);

        self.playback = Some(Playback {
            started_ms: now_ms(),
            buffer_duration,
            trim_start,
            trim_end,
            #[cfg(target_arch = "wasm32")]
            audio,
        });
    }

    /// 再生を止める。`AudioBufferPlayer.stop()` は onended を呼ばない。
    pub fn stop(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(mut playback) = self.playback.take() {
            if let Some(audio) = playback.audio.take() {
                // `AudioBufferSourceNode::stop` は deprecated なので親クラスのものを使う。
                let _ = web_sys::AudioScheduledSourceNode::stop(&audio.source);
            }
            return;
        }
        self.playback = None;
    }

    pub fn is_playing(&self) -> bool {
        self.playback.is_some()
    }

    /// 現在の再生位置（サウンド全体に対する 0..1）。終端に達したら `None`。
    ///
    /// JS は `requestAnimationFrame` ごとに `percentage + trimStart` を通知し、
    /// `trimEnd` に達すると停止する。ここでは毎フレーム同じ計算をする。
    pub fn poll(&mut self) -> Option<f32> {
        let playback = self.playback.as_ref()?;
        let elapsed = (now_ms() - playback.started_ms) / 1000.0;
        let percentage = elapsed / playback.buffer_duration;
        let playhead = percentage as f32 + playback.trim_start;
        if playhead < playback.trim_end {
            Some(playhead)
        } else {
            self.stop();
            None
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
}

#[cfg(target_arch = "wasm32")]
fn start_webaudio(buffer: &AudioBuffer, trim_start: f32, trim_end: f32) -> Option<WebAudio> {
    let context = web_sys::AudioContext::new().ok()?;
    let _ = context.resume();
    let audio_buffer = context
        .create_buffer(1, buffer.samples.len() as u32, buffer.sample_rate as f32)
        .ok()?;
    audio_buffer.copy_to_channel(&buffer.samples, 0).ok()?;
    let source: web_sys::AudioBufferSourceNode = context.create_buffer_source().ok()?;
    source.set_buffer(Some(&audio_buffer));
    source.connect_with_audio_node(&context.destination()).ok()?;
    let duration = buffer.duration();
    let offset = duration * trim_start as f64;
    let play_duration = duration * (trim_end - trim_start) as f64;
    source
        .start_with_when_and_grain_offset_and_grain_duration(0.0, offset, play_duration)
        .ok()?;
    Some(WebAudio { _context: context, source })
}
