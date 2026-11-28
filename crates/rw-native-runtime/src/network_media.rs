//! HTTP for the two built-in extensions that send block text to a service.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use rw_host_core::{SecurityCapability, SecurityDecision, SecurityPolicy};
use rw_native_audio::{DecodedSound, decode_audio};
use rw_native_extensions::text2speech::{
    SpeechRequest, TTS_SERVER_HOST, TTS_SERVER_TIMEOUT_MS,
};
use rw_native_extensions::translate::{TRANSLATE_SERVER_TIMEOUT_MS, TRANSLATE_SERVER_URL};

type HttpGet = dyn Fn(&str, Duration) -> Option<HttpResponse> + Send + Sync;

struct HttpResponse {
    status: u16,
    body: Vec<u8>,
}

pub(crate) enum Request {
    Translate { language: String, text: String },
    Speech(SpeechRequest),
}

pub(crate) enum Response {
    Translation(String),
    Speech(DecodedSound),
}

pub(crate) struct NetworkMedia {
    get: Arc<HttpGet>,
    workers: Arc<()>,
    requests: HashMap<u32, (bool, Receiver<Option<Response>>)>,
    next_id: u32,
}

impl Default for NetworkMedia {
    fn default() -> Self {
        // The normal fetch policy allows TurboWarp. Speech is another built-in
        // service, scoped to the hard-coded endpoint below. Custom extensions
        // cannot call this transport or grant themselves access to other URLs.
        let mut policy = SecurityPolicy::default();
        policy.allow_session(&SecurityCapability::Fetch { url: TTS_SERVER_HOST.into() });
        let get = move |url: &str, timeout| {
            if policy.check(&SecurityCapability::Fetch { url: url.into() }) != SecurityDecision::Allow {
                return None;
            }
            let config = ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .max_redirects(0)
                .http_status_as_error(false)
                .build();
            let mut response = ureq::Agent::new_with_config(config).get(url).call().ok()?;
            Some(HttpResponse {
                status: response.status().as_u16(),
                body: response.body_mut().read_to_vec().ok()?,
            })
        };
        Self::new(Arc::new(get))
    }
}

impl NetworkMedia {
    fn new(get: Arc<HttpGet>) -> Self {
        Self {
            get,
            workers: Arc::new(()),
            requests: HashMap::new(),
            next_id: 0,
        }
    }

    pub(crate) fn start(&mut self, request: Request) -> Option<u32> {
        // Cancelled work still occupies a slot until its HTTP request returns.
        if self.requests.len() >= 8 || Arc::strong_count(&self.workers) > 8 {
            return None;
        }
        let speech = matches!(&request, Request::Speech(_));
        let get = self.get.clone();
        let worker = self.workers.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("scratch-media-http".into()).spawn(move || {
            let _worker = worker;
            let _ = tx.send(execute(&request, get.as_ref()));
        }).ok()?;
        self.next_id = self.next_id.wrapping_add(1);
        self.requests.insert(self.next_id, (speech, rx));
        Some(self.next_id)
    }

    pub(crate) fn poll(&mut self, id: u32) -> Poll {
        let Some((_, rx)) = self.requests.get(&id) else { return Poll::Done(None) };
        let response = match rx.try_recv() {
            Ok(response) => response,
            Err(TryRecvError::Empty) => return Poll::Pending,
            Err(TryRecvError::Disconnected) => None,
        };
        self.requests.remove(&id);
        Poll::Done(response)
    }

    pub(crate) fn cancel_speech(&mut self) {
        self.requests.retain(|_, (speech, _)| !*speech);
    }

    pub(crate) fn reset(&mut self) {
        self.requests.clear();
    }
}

pub(crate) enum Poll {
    Pending,
    Done(Option<Response>),
}

fn execute(request: &Request, get: &HttpGet) -> Option<Response> {
    match request {
        Request::Translate { language, text } => {
            let url = format!(
                "{TRANSLATE_SERVER_URL}translate?language={}&text={}",
                encode_component(language), encode_component(text)
            );
            let response = get(&url, Duration::from_millis(TRANSLATE_SERVER_TIMEOUT_MS))?;
            let result: Translation = serde_json::from_slice(&response.body).ok()?;
            Some(Response::Translation(result.result))
        }
        Request::Speech(request) => {
            let url = format!(
                "{TTS_SERVER_HOST}/synth?locale={}&gender={}&text={}",
                encode_component(&request.speech_synth_locale),
                request.gender.as_str(),
                encode_component(&request.text)
            );
            let response = get(&url, Duration::from_millis(TTS_SERVER_TIMEOUT_MS))?;
            if response.status != 200 {
                return None;
            }
            decode_speech(&response.body, request.playback_rate, request.volume_percent).map(Response::Speech)
        }
    }
}

#[derive(serde::Deserialize)]
struct Translation {
    result: String,
}

pub(crate) fn decode_speech(bytes: &[u8], rate: f64, volume: f64) -> Option<DecodedSound> {
    let sound = decode_audio(bytes, None).ok()?;
    let sample_rate = (f64::from(sound.sample_rate) * rate).round() as u32;
    let gain = (volume / 100.0) as f32;
    let samples = sound.samples.iter().map(|sample| sample * gain).collect();
    Some(DecodedSound::new(sample_rate, sound.channels, samples))
}

/// Match encodeURIComponent in the Scratch extension requests.
fn encode_component(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(b >> 4)]));
            encoded.push(char::from(HEX[usize::from(b & 15)]));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use rw_native_audio::NativeAudioEngine;
    use rw_native_extensions::text2speech::Text2SpeechExtension;

    use crate::isolate::V8Host;

    #[test]
    fn translate_uses_turbowarp_parameters_and_does_not_cache_failures_in_transport() {
        let request = Request::Translate { language: "es".into(), text: "雨 + ?".into() };
        assert!(execute(&request, &|_, _| None).is_none());
        let response = execute(&request, &|url, timeout| {
            assert_eq!(url, "https://trampoline.turbowarp.org/translate/translate?language=es&text=%E9%9B%A8%20%2B%20%3F");
            assert_eq!(timeout, Duration::from_secs(10));
            Some(HttpResponse { status: 200, body: br#"{"result":"lluvia"}"#.to_vec() })
        });
        assert!(matches!(response, Some(Response::Translation(text)) if text == "lluvia"));
    }

    #[test]
    fn speech_requests_scratch_audio_and_decodes_it_with_voice_settings() {
        let mut speech = Text2SpeechExtension::new("ja");
        speech.set_voice("sprite", "kitten");
        let request = Request::Speech(speech.build_request("sprite", "hello! world"));
        let response = execute(&request, &|url, timeout| {
            assert_eq!(url, "https://synthesis-service.scratch.mit.edu/synth?locale=en-US&gender=female&text=meow%20meow");
            assert_eq!(timeout, Duration::from_secs(10));
            let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0".to_vec();
            wav.extend_from_slice(&8192_i16.to_le_bytes());
            Some(HttpResponse { status: 200, body: wav })
        });
        let Some(Response::Speech(sound)) = response else { panic!("missing PCM") };
        assert_eq!(sound.sample_rate, 11_280);
        assert_eq!(sound.channels, 1);
        assert!((sound.samples[0] - 0.625).abs() < 0.001);
        assert!(execute(&request, &|_, _| Some(HttpResponse { status: 200, body: vec![0, 1] })).is_none());
    }

    #[test]
    fn translate_resolves_the_vm_promise_and_serves_the_last_result_from_cache() {
        let mut host = V8Host::new(NativeAudioEngine::new_headless(44_100), false).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        host.extension_bindings_mut().network = Some(NetworkMedia::new(Arc::new(move |_, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Some(HttpResponse { status: 200, body: br#"{"result":"hola"}"#.to_vec() })
        })));
        host.send_command_json(r#"{"type":"raw","method":"loadBuiltinExtension","args_json":"[\"translate\"]"}"#).unwrap();
        host.pump().unwrap();
        assert_eq!(host.eval_json(r#"(() => {
            globalThis.translateHello = () => runtime.getOpcodeFunction('translate_getTranslate')(
                {WORDS: 'hello', LANGUAGE: 'es'});
            const request = translateHello();
            request.then(result => { globalThis.translated = result; });
            return typeof request.then;
        })()"#).unwrap(), r#""function""#);

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            host.pump().unwrap();
            if host.eval_json("globalThis.translated").unwrap() == r#""hola""# {
                break;
            }
            assert!(Instant::now() < deadline, "translation promise did not resolve");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(host.eval_json("translateHello()").unwrap(), r#""hola""#);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
