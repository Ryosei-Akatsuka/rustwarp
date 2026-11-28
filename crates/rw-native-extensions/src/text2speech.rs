//! Scratch 3.0 Text to Speech extension (`text2speech`).
//!
//! Ported from `reference/scratch-vm/src/extensions/scratch3_text2speech/index.js`.
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::pen::wrap_clamp;
use crate::translate::language_code_from_name;

/// Target custom-state key (`scratch3_text2speech/index.js:347-349`).
pub const TTS_STATE_KEY: &str = "Scratch.text2speech";

/// Upstream synthesis service host (`scratch3_text2speech/index.js:30`).
pub const TTS_SERVER_HOST: &str = "https://synthesis-service.scratch.mit.edu";

/// Upstream HTTP timeout in milliseconds (`scratch3_text2speech/index.js:36`).
pub const TTS_SERVER_TIMEOUT_MS: u64 = 10_000;

/// Speech playback volume percentage (`scratch3_text2speech/index.js:42`).
pub const SPEECH_VOLUME_PERCENT: f64 = 250.0;

/// Maximum spoken text length (`scratch3_text2speech/index.js:722`: `words.substring(0, 128)`).
pub const MAX_TEXT_LENGTH: usize = 128;

/// Default TTS Scratch locale (`scratch3_text2speech/index.js:86, 365-367`).
pub const DEFAULT_TTS_LANGUAGE: &str = "en";

/// Playback rate for Tenor on single-gender languages (`scratch3_text2speech/index.js:72`).
pub const FEMALE_TENOR_RATE: f64 = 0.89;

/// Playback rate for Giant on single-gender languages (`scratch3_text2speech/index.js:77`).
pub const FEMALE_GIANT_RATE: f64 = 0.79;

/// Speech synthesis gender parameter (`scratch3_text2speech/index.js:152-189, 704`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechGender {
    Female,
    Male,
}

impl SpeechGender {
    /// Upstream query string parameter value (`"female"` / `"male"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Female => "female",
            Self::Male => "male",
        }
    }
}

/// Scratch 3.0 Text-to-Speech voice presets (`scratch3_text2speech/index.js:47-67, 144-192`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Voice {
    #[default]
    Alto,
    Tenor,
    Squeak,
    Giant,
    Kitten,
}

impl Voice {
    /// Ordered list of all 5 Scratch voices (`scratch3_text2speech/index.js:144-192`).
    pub const ALL: [Voice; 5] = [
        Voice::Alto,
        Voice::Tenor,
        Voice::Squeak,
        Voice::Giant,
        Voice::Kitten,
    ];

    /// Upstream Scratch voice ID string (`scratch3_text2speech/index.js:47-67`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Alto => "ALTO",
            Self::Tenor => "TENOR",
            Self::Squeak => "SQUEAK",
            Self::Giant => "GIANT",
            Self::Kitten => "KITTEN",
        }
    }

    /// Default English menu name (`scratch3_text2speech/index.js:147-190`).
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Alto => "alto",
            Self::Tenor => "tenor",
            Self::Squeak => "squeak",
            Self::Giant => "giant",
            Self::Kitten => "kitten",
        }
    }

    /// Default synthesis gender (`scratch3_text2speech/index.js:152-188`).
    pub const fn gender(self) -> SpeechGender {
        match self {
            Self::Alto | Self::Squeak | Self::Kitten => SpeechGender::Female,
            Self::Tenor | Self::Giant => SpeechGender::Male,
        }
    }

    /// Default playback rate (`scratch3_text2speech/index.js:153-189`).
    pub const fn playback_rate(self) -> f64 {
        match self {
            Self::Alto | Self::Tenor => 1.0,
            Self::Squeak => 1.19, // +3 semitones
            Self::Giant => 0.84,  // -3 semitones
            Self::Kitten => 1.41, // +6 semitones
        }
    }

    /// Parse a Scratch `VOICE` block argument: supports exact IDs (`ALTO`, `TENOR`, ...),
    /// case-insensitive names, or 1-indexed wrapped numbers (`scratch3_text2speech/index.js:651-664`).
    pub fn parse_block_arg(arg: &str) -> Option<Self> {
        let trimmed = arg.trim();
        if let Ok(num) = trimmed.parse::<i32>() {
            let idx = wrap_clamp((num - 1) as f64, 0.0, (Self::ALL.len() - 1) as f64) as usize;
            return Some(Self::ALL[idx]);
        }
        match trimmed.to_ascii_uppercase().as_str() {
            "ALTO" => Some(Self::Alto),
            "TENOR" => Some(Self::Tenor),
            "SQUEAK" => Some(Self::Squeak),
            "GIANT" => Some(Self::Giant),
            "KITTEN" => Some(Self::Kitten),
            _ => None,
        }
    }
}

/// Metadata for each spoken language supported by Scratch Text-to-Speech
/// (`scratch3_text2speech/index.js:214-341`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TtsLanguageInfo {
    /// Canonical extension locale ID (`scratch3_text2speech/index.js:82-104`).
    pub id: &'static str,
    /// Untranslated English display name (`scratch3_text2speech/index.js:217-335`).
    pub name: &'static str,
    /// Scratch editor locales mapping to this extension locale.
    pub locales: &'static [&'static str],
    /// Locale code sent to the speech synthesis service (`speechSynthLocale`).
    pub speech_synth_locale: &'static str,
    /// Whether the synthesis backend only has a female voice (`singleGender: true`).
    pub single_gender: bool,
}

/// Exact 23 languages supported by Scratch Text-to-Speech
/// (`scratch3_text2speech/index.js:82-104, 214-341`).
pub const TTS_LANGUAGES: &[TtsLanguageInfo] = &[
    TtsLanguageInfo { id: "ar", name: "Arabic", locales: &["ar"], speech_synth_locale: "arb", single_gender: true },
    TtsLanguageInfo { id: "zh-cn", name: "Chinese (Mandarin)", locales: &["zh-cn", "zh-tw"], speech_synth_locale: "cmn-CN", single_gender: true },
    TtsLanguageInfo { id: "da", name: "Danish", locales: &["da"], speech_synth_locale: "da-DK", single_gender: false },
    TtsLanguageInfo { id: "nl", name: "Dutch", locales: &["nl"], speech_synth_locale: "nl-NL", single_gender: false },
    TtsLanguageInfo { id: "en", name: "English", locales: &["en"], speech_synth_locale: "en-US", single_gender: false },
    TtsLanguageInfo { id: "fr", name: "French", locales: &["fr"], speech_synth_locale: "fr-FR", single_gender: false },
    TtsLanguageInfo { id: "de", name: "German", locales: &["de"], speech_synth_locale: "de-DE", single_gender: false },
    TtsLanguageInfo { id: "hi", name: "Hindi", locales: &["hi"], speech_synth_locale: "hi-IN", single_gender: true },
    TtsLanguageInfo { id: "is", name: "Icelandic", locales: &["is"], speech_synth_locale: "is-IS", single_gender: false },
    TtsLanguageInfo { id: "it", name: "Italian", locales: &["it"], speech_synth_locale: "it-IT", single_gender: false },
    TtsLanguageInfo { id: "ja", name: "Japanese", locales: &["ja", "ja-hira"], speech_synth_locale: "ja-JP", single_gender: false },
    TtsLanguageInfo { id: "ko", name: "Korean", locales: &["ko"], speech_synth_locale: "ko-KR", single_gender: true },
    TtsLanguageInfo { id: "nb", name: "Norwegian", locales: &["nb", "nn"], speech_synth_locale: "nb-NO", single_gender: true },
    TtsLanguageInfo { id: "pl", name: "Polish", locales: &["pl"], speech_synth_locale: "pl-PL", single_gender: false },
    TtsLanguageInfo { id: "pt-br", name: "Portuguese (Brazilian)", locales: &["pt-br"], speech_synth_locale: "pt-BR", single_gender: false },
    TtsLanguageInfo { id: "pt", name: "Portuguese (European)", locales: &["pt"], speech_synth_locale: "pt-PT", single_gender: false },
    TtsLanguageInfo { id: "ro", name: "Romanian", locales: &["ro"], speech_synth_locale: "ro-RO", single_gender: true },
    TtsLanguageInfo { id: "ru", name: "Russian", locales: &["ru"], speech_synth_locale: "ru-RU", single_gender: false },
    TtsLanguageInfo { id: "es", name: "Spanish (European)", locales: &["es"], speech_synth_locale: "es-ES", single_gender: false },
    TtsLanguageInfo { id: "es-419", name: "Spanish (Latin American)", locales: &["es-419"], speech_synth_locale: "es-US", single_gender: false },
    TtsLanguageInfo { id: "sv", name: "Swedish", locales: &["sv"], speech_synth_locale: "sv-SE", single_gender: true },
    TtsLanguageInfo { id: "tr", name: "Turkish", locales: &["tr"], speech_synth_locale: "tr-TR", single_gender: true },
    TtsLanguageInfo { id: "cy", name: "Welsh", locales: &["cy"], speech_synth_locale: "cy-GB", single_gender: true },
];

/// Normalize a Scratch locale or dropped language name to its canonical TTS [`TtsLanguageInfo`]
/// (`scratch3_text2speech/index.js:515-552, 582-584`).
pub fn normalize_tts_language(input: &str) -> Option<TtsLanguageInfo> {
    let lower = input.trim().to_lowercase();

    // 1. Direct match against any supported locale (including `zh-tw` -> `zh-cn`, `ja-hira` -> `ja`, `nn` -> `nb`)
    if let Some(info) = TTS_LANGUAGES
        .iter()
        .copied()
        .find(|lang| lang.locales.contains(&lower.as_str()))
    {
        return Some(info);
    }

    // 2. Match dropped language names (e.g. "Japanese", "にほんご", "French") via Translate table
    if let Some(code) = language_code_from_name(&lower)
        && let Some(info) = TTS_LANGUAGES
            .iter()
            .copied()
            .find(|lang| lang.locales.contains(&code))
    {
        return Some(info);
    }

    None
}

/// Check if a Scratch locale is supported by Text-to-Speech (`scratch3_text2speech/index.js:582-584`).
pub fn is_supported_tts_locale(locale: &str) -> bool {
    let lower = locale.trim().to_lowercase();
    TTS_LANGUAGES
        .iter()
        .any(|lang| lang.locales.contains(&lower.as_str()))
}

/// Transform input text for the Kitten voice (`words.replace(/\S+/g, 'meow')`,
/// `scratch3_text2speech/index.js:713-715`).
pub fn kittenize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for ch in text.chars() {
        // ECMAScript's \s includes BOM and excludes NEXT LINE.
        if (ch.is_whitespace() && ch != '\u{85}') || ch == '\u{feff}' {
            in_word = false;
            out.push(ch);
        } else if !in_word {
            in_word = true;
            out.push_str("meow");
        }
    }
    out
}

/// Truncate spoken text to at most `MAX_TEXT_LENGTH` (128) UTF-16 code units
/// (`scratch3_text2speech/index.js:722`: `words.substring(0, 128)`).
pub fn truncate_tts_text(text: &str) -> String {
    let mut units = 0;
    text.chars().take_while(|ch| {
        units += ch.len_utf16();
        units <= MAX_TEXT_LENGTH
    }).collect()
}

/// Synthesized speech request sent to a [`SpeechProvider`]
/// (`scratch3_text2speech/index.js:690-753`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechRequest {
    /// Spoken text after Kitten transform (if applicable) and 128-char cap.
    pub text: String,
    /// Target synthesis locale (e.g. `"en-US"`, `"ja-JP"`, `"cmn-CN"`, `"arb"`).
    pub speech_synth_locale: String,
    /// Requested synthesis gender (`female` / `male`).
    pub gender: SpeechGender,
    /// Playback speed multiplier (`1.0`, `1.19`, `0.84`, `1.41`, `0.89`, `0.79`).
    pub playback_rate: f64,
    /// Output volume percentage (`250.0` matching `SPEECH_VOLUME`).
    pub volume_percent: f64,
}

/// Speech synthesis output returned by a [`SpeechProvider`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpeechResult {
    /// Optional encoded audio bytes (e.g. MP3/WAV/PCM) for playback.
    pub audio_bytes: Vec<u8>,
    /// Effective playback rate.
    pub playback_rate: f64,
    /// Effective volume percentage.
    pub volume_percent: f64,
}

/// Thin platform trait for Text-to-Speech synthesis on Native and Web (`wasm32`)
/// (`scratch3_text2speech/index.js:718-763`).
pub trait SpeechProvider {
    /// Synthesize and play (or return audio for) a [`SpeechRequest`].
    fn speak(&mut self, request: &SpeechRequest) -> Result<SpeechResult, String>;

    /// Stop all currently active speech playback (`PROJECT_STOP_ALL`, `index.js:678-682`).
    fn stop_all(&mut self);
}

/// Deterministic mock [`SpeechProvider`] recording all requests for tests.
#[derive(Clone, Debug, Default)]
pub struct MockSpeechProvider {
    requests: Vec<SpeechRequest>,
    stop_count: usize,
    fail_with: Option<String>,
}

impl MockSpeechProvider {
    /// Create a new empty mock speech provider.
    pub fn new() -> Self {
        Self::default()
    }

    /// Force an error on subsequent [`SpeechProvider::speak`] calls.
    pub fn set_error(&mut self, err: Option<String>) {
        self.fail_with = err;
    }

    /// Inspect all recorded [`SpeechRequest`]s.
    pub fn requests(&self) -> &[SpeechRequest] {
        &self.requests
    }

    /// Count of [`SpeechProvider::stop_all`] invocations.
    pub const fn stop_count(&self) -> usize {
        self.stop_count
    }
}

impl SpeechProvider for MockSpeechProvider {
    fn speak(&mut self, request: &SpeechRequest) -> Result<SpeechResult, String> {
        self.requests.push(request.clone());
        if let Some(ref err) = self.fail_with {
            return Err(err.clone());
        }
        Ok(SpeechResult {
            audio_bytes: request.text.as_bytes().to_vec(),
            playback_rate: request.playback_rate,
            volume_percent: request.volume_percent,
        })
    }

    fn stop_all(&mut self) {
        self.stop_count += 1;
    }
}

/// Per-target TTS state (`scratch3_text2speech/index.js:355-359`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text2SpeechTargetState {
    pub voice: Voice,
}

/// Scratch 3.0 Text-to-Speech extension controller (`scratch3_text2speech/index.js:110-765`).
#[derive(Clone, Debug)]
pub struct Text2SpeechExtension {
    language: TtsLanguageInfo,
    targets: HashMap<String, Text2SpeechTargetState>,
}

impl Default for Text2SpeechExtension {
    fn default() -> Self {
        Self::new(DEFAULT_TTS_LANGUAGE)
    }
}

impl Text2SpeechExtension {
    /// Create a new Text-to-Speech extension initialized from the editor locale
    /// (falling back to English if unsupported, `scratch3_text2speech/index.js:500-538`).
    pub fn new(editor_locale: &str) -> Self {
        let language = normalize_tts_language(editor_locale)
            .or_else(|| normalize_tts_language(DEFAULT_TTS_LANGUAGE))
            .expect("English must always be present in TTS_LANGUAGES");
        Self {
            language,
            targets: HashMap::new(),
        }
    }

    /// Current stage TTS language metadata.
    pub const fn current_language(&self) -> TtsLanguageInfo {
        self.language
    }

    /// Current stage TTS Scratch locale ID (e.g. `"en"`, `"ja"`, `"zh-cn"`).
    pub const fn current_language_id(&self) -> &'static str {
        self.language.id
    }

    /// Execute `set language to [LANGUAGE]` (`scratch3_text2speech/index.js:515-538, 671-673`).
    /// Leaves the current language unchanged if the argument is unrecognized.
    pub fn set_language(&mut self, locale_or_name: &str) -> bool {
        if let Some(info) = normalize_tts_language(locale_or_name) {
            self.language = info;
            true
        } else {
            false
        }
    }

    /// Get a target's voice (default [`Voice::Alto`], `scratch3_text2speech/index.js:355-359`).
    pub fn voice_for(&self, target_id: &str) -> Voice {
        self.targets
            .get(target_id)
            .map_or(Voice::Alto, |s| s.voice)
    }

    /// Execute `set voice to [VOICE]` (`scratch3_text2speech/index.js:648-665`).
    pub fn set_voice(&mut self, target_id: &str, voice_arg: &str) -> bool {
        if let Some(voice) = Voice::parse_block_arg(voice_arg) {
            self.targets
                .entry(target_id.to_owned())
                .or_default()
                .voice = voice;
            true
        } else {
            false
        }
    }

    /// Clone a source target's TTS voice state (`scratch3_text2speech/index.js:390-397`).
    pub fn clone_target_state(&mut self, source_id: &str, new_id: &str) {
        if let Some(state) = self.targets.get(source_id).copied() {
            self.targets.insert(new_id.to_owned(), state);
        }
    }

    /// Build the exact [`SpeechRequest`] for a target and text
    /// (`scratch3_text2speech/index.js:690-723`).
    pub fn build_request(&self, target_id: &str, words: &str) -> SpeechRequest {
        let voice = self.voice_for(target_id);
        let mut gender = voice.gender();
        let mut playback_rate = voice.playback_rate();
        let mut speech_synth_locale = self.language.speech_synth_locale;

        // Single-gender language override (`scratch3_text2speech/index.js:700-711`)
        if self.language.single_gender {
            gender = SpeechGender::Female;
            match voice {
                Voice::Tenor => playback_rate = FEMALE_TENOR_RATE,
                Voice::Giant => playback_rate = FEMALE_GIANT_RATE,
                _ => {}
            }
        }

        // Kitten voice replaces words with "meow" and forces en-US (`index.js:713-716`)
        let prepared_text = if voice == Voice::Kitten {
            speech_synth_locale = "en-US";
            truncate_tts_text(&kittenize_text(words))
        } else {
            truncate_tts_text(words)
        };

        SpeechRequest {
            text: prepared_text,
            speech_synth_locale: speech_synth_locale.to_owned(),
            gender,
            playback_rate,
            volume_percent: SPEECH_VOLUME_PERCENT,
        }
    }

    /// Execute `speak [WORDS]` through the platform [`SpeechProvider`]
    /// (`scratch3_text2speech/index.js:690-764`).
    pub fn speak(
        &self,
        target_id: &str,
        words: &str,
        provider: &mut dyn SpeechProvider,
    ) -> Result<SpeechResult, String> {
        let req = self.build_request(target_id, words);
        provider.speak(&req)
    }

    /// Stop all speech playback (`scratch3_text2speech/index.js:678-682`).
    pub fn stop_all(&self, provider: &mut dyn SpeechProvider) {
        provider.stop_all();
    }
}
