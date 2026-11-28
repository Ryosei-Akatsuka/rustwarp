//! Desktop media setup and sound recorder commands from the existing editor modal.

#[cfg(all(feature = "native-camera", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod camera;

use std::sync::Arc;

use rw_core::Event;
use rw_native_audio::input::{InputStatus, Microphone, Recording};
use rw_native_audio::{AudioBackend, VoiceId};
use rw_native_runtime::NativeRuntime;
use rw_sound::audio::AudioBuffer;
use serde_json::Value;

#[derive(Default)]
pub(crate) struct DesktopMedia {
    microphone: Option<Arc<Microphone>>,
    listening_target: Option<String>,
    ready: bool,
    recording: Option<Recording>,
    preview: Option<VoiceId>,
}

impl DesktopMedia {
    pub(crate) fn install(vm: &mut NativeRuntime, interactive: bool) -> Self {
        if !interactive {
            return Self::default();
        }
        vm.enable_builtin_network_media();
        #[cfg(all(feature = "native-camera", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        vm.set_video_frame_provider(Some(Box::new(camera::DesktopCamera::default())));
        let microphone = Arc::new(Microphone::default());
        vm.audio_engine_mut().set_loudness_source(microphone.clone());
        Self { microphone: Some(microphone), ..Default::default() }
    }

    pub(crate) fn reset(&mut self, vm: &mut NativeRuntime) {
        if let Some(mic) = &self.microphone {
            mic.reset();
        }
        self.recording = None;
        self.ready = false;
        self.listening_target = None;
        if let Some(voice) = self.preview.take() {
            vm.stop_editor_preview(voice);
        }
    }

    pub(crate) fn poll(&mut self, vm: &NativeRuntime, events: &mut Vec<Event>) {
        if self.preview.is_some_and(|voice| !vm.audio_engine().is_voice_playing(voice)) {
            self.preview = None;
            events.push(Event::SoundRecorderPlaybackEnded);
        }
        if self.listening_target.is_none() || self.recording.is_some() {
            return;
        }
        let Some(mic) = &self.microphone else { return };
        match mic.status() {
            InputStatus::Ready(sample_rate) => {
                if !self.ready {
                    self.ready = true;
                    events.push(Event::SoundRecorderReady { sample_rate });
                }
                events.push(Event::SoundRecorderLevel { level: mic.recording_level() });
            }
            InputStatus::Failed(message) => {
                self.listening_target = None;
                self.ready = false;
                mic.cancel_recording();
                events.push(Event::SoundRecorderError { message });
            }
            _ => {}
        }
    }

    pub(crate) fn command(
        &mut self,
        vm: &mut NativeRuntime,
        events: &mut Vec<Event>,
        method: &str,
        args: &Value,
    ) -> bool {
        let result = match method {
            "recordSound" | "soundRecorder.listen" => self.listen(vm, events),
            "soundRecorder.start" => self.start(),
            "soundRecorder.stop" => self.stop(events),
            "soundRecorder.play" => {
                self.stop_preview(vm, events);
                self.play(vm, events, args)
            }
            "soundRecorder.stopPlayback" => {
                self.stop_preview(vm, events);
                Ok(())
            }
            "soundRecorder.encode" => {
                self.stop_preview(vm, events);
                self.encode(vm, events, args)
            }
            "soundRecorder.cancel" => {
                if let Some(mic) = &self.microphone {
                    mic.cancel_recording();
                }
                self.listening_target = None;
                self.ready = false;
                self.recording = None;
                self.stop_preview(vm, events);
                Ok(())
            }
            _ => return false,
        };
        if let Err(message) = result {
            events.push(Event::SoundRecorderError { message });
        }
        true
    }

    fn listen(&mut self, vm: &mut NativeRuntime, events: &mut Vec<Event>) -> Result<(), String> {
        self.stop_preview(vm, events);
        events.push(Event::SoundRecorderOpened);
        self.recording = None;
        self.ready = false;
        self.listening_target = None;
        let mic = self.microphone.as_ref().ok_or("Microphone input is unavailable.")?;
        let target = vm.get_target(None).map_err(|err| err.to_string())?
            .ok_or("There is no editing target for this recording.")?;
        self.listening_target = Some(target.id);
        mic.listen();
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.microphone.as_ref().filter(|mic| mic.start_recording())
            .ok_or("The microphone is not ready.".into()).map(|_| ())
    }

    fn stop(&mut self, events: &mut Vec<Event>) -> Result<(), String> {
        let microphone = self.microphone.as_ref().ok_or("Microphone input is unavailable.")?;
        let recording = microphone.stop_recording().ok_or("The microphone is not recording.")?;
        events.push(Event::SoundRecorderStopped {
            samples: recording.samples.clone(),
            levels: recording.levels.clone(),
            sample_rate: recording.sample_rate,
            trim_start: recording.trim_start,
            trim_end: recording.trim_end,
        });
        if !recording.samples.is_empty() {
            self.recording = Some(recording);
        }
        Ok(())
    }

    fn play(&mut self, vm: &mut NativeRuntime, events: &mut Vec<Event>, args: &Value) -> Result<(), String> {
        let (recording, samples) = self.selection(args)?;
        self.preview = vm.play_editor_preview(samples, recording.sample_rate);
        if self.preview.is_none() {
            events.push(Event::SoundRecorderPlaybackEnded);
        }
        Ok(())
    }

    fn stop_preview(&mut self, vm: &mut NativeRuntime, events: &mut Vec<Event>) {
        if let Some(voice) = self.preview.take() {
            vm.stop_editor_preview(voice);
            events.push(Event::SoundRecorderPlaybackEnded);
        }
    }

    fn encode(&self, vm: &mut NativeRuntime, events: &mut Vec<Event>, args: &Value) -> Result<(), String> {
        let (recording, samples) = self.selection(args)?;
        let name = args["name"].as_str().unwrap_or("recording1");
        let rate = recording.sample_rate;
        let wav = AudioBuffer::new(samples.to_vec(), rate).encode_wav();
        if args["add"].as_bool() == Some(true) {
            let target = self.listening_target.as_deref().ok_or("Recording target is unavailable.")?;
            vm.add_recorded_sound(target, name, rate, samples.len(), wav).map_err(|err| err.to_string())?;
        } else {
            events.push(Event::SoundRecorderEncoded { name: name.into(), wav });
        }
        Ok(())
    }

    fn selection(&self, args: &Value) -> Result<(&Recording, &[f32]), String> {
        let recording = self.recording.as_ref().ok_or("There is no recording.")?;
        let start = args["trimStart"].as_f64().unwrap_or(0.0);
        let end = args["trimEnd"].as_f64().unwrap_or(1.0);
        let samples = recording.selection(start, end).ok_or("Invalid recording range.")?;
        Ok((recording, samples))
    }
}
