//! Scratch 3.0 Translate extension (`translate`).
//!
//! Ported from `reference/scratch-vm/src/extensions/scratch3_translate/index.js` and
//! `scratch-translate-extension-languages` (`index.js` & `languages.json`).
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

/// Target custom-state key (`scratch3_translate/index.js:91-93`).
pub const TRANSLATE_STATE_KEY: &str = "Scratch.translate";

/// Upstream TurboWarp translate server base URL (`scratch3_translate/index.js:27`).
pub const TRANSLATE_SERVER_URL: &str = "https://trampoline.turbowarp.org/translate/";

/// Upstream HTTP timeout in milliseconds (`scratch3_translate/index.js:33`).
pub const TRANSLATE_SERVER_TIMEOUT_MS: u64 = 10_000;

/// Default maximum cached `(lang, text)` entries.
pub const DEFAULT_CACHE_CAPACITY: usize = 256;

/// Entry in Scratch's Translate language table (`scratch-translate-extension-languages/languages.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TranslateLanguage {
    /// Canonical lowercase Scratch locale code (keys of `languageNames.menuMap`).
    pub code: &'static str,
    /// English display name (from `languageNames.menuMap['en']`).
    pub english_name: &'static str,
    /// Localized self-name / endonym (returned by `getViewerLanguage()`, `scratch3_translate/index.js:174-191`).
    pub native_name: &'static str,
}

/// All 51 Scratch Translate locale entries (`scratch-translate-extension-languages/languages.json`).
pub const TRANSLATE_LANGUAGES: &[TranslateLanguage] = &[
    TranslateLanguage { code: "am", english_name: "Amharic", native_name: "አማርኛ" },
    TranslateLanguage { code: "ar", english_name: "Arabic", native_name: "العربية" },
    TranslateLanguage { code: "az", english_name: "Azerbaijani", native_name: "Azərbaycan" },
    TranslateLanguage { code: "bg", english_name: "Bulgarian", native_name: "български" },
    TranslateLanguage { code: "ca", english_name: "Catalan", native_name: "català" },
    TranslateLanguage { code: "cs", english_name: "Czech", native_name: "čeština" },
    TranslateLanguage { code: "cy", english_name: "Welsh", native_name: "Cymraeg" },
    TranslateLanguage { code: "da", english_name: "Danish", native_name: "Dansk" },
    TranslateLanguage { code: "de", english_name: "German", native_name: "Deutsch" },
    TranslateLanguage { code: "el", english_name: "Greek", native_name: "Ελληνικά" },
    TranslateLanguage { code: "en", english_name: "English", native_name: "English" },
    TranslateLanguage { code: "es", english_name: "Spanish", native_name: "español" },
    TranslateLanguage { code: "es-419", english_name: "Spanish", native_name: "español" },
    TranslateLanguage { code: "et", english_name: "Estonian", native_name: "eesti" },
    TranslateLanguage { code: "eu", english_name: "Basque", native_name: "euskara" },
    TranslateLanguage { code: "fa", english_name: "Persian", native_name: "فارسی" },
    TranslateLanguage { code: "fi", english_name: "Finnish", native_name: "suomi" },
    TranslateLanguage { code: "fr", english_name: "French", native_name: "Français" },
    TranslateLanguage { code: "ga", english_name: "Irish Gaelic", native_name: "Gaeilge" },
    TranslateLanguage { code: "gd", english_name: "Scots Gaelic", native_name: "Gàidhlig" },
    TranslateLanguage { code: "gl", english_name: "Galician", native_name: "galego" },
    TranslateLanguage { code: "he", english_name: "Hebrew", native_name: "עברית" },
    TranslateLanguage { code: "hr", english_name: "Croatian", native_name: "hrvatski" },
    TranslateLanguage { code: "hu", english_name: "Hungarian", native_name: "magyar" },
    TranslateLanguage { code: "id", english_name: "Indonesian", native_name: "Indonesia" },
    TranslateLanguage { code: "is", english_name: "Icelandic", native_name: "íslenska" },
    TranslateLanguage { code: "it", english_name: "Italian", native_name: "Italiano" },
    TranslateLanguage { code: "ja", english_name: "Japanese", native_name: "日本語" },
    TranslateLanguage { code: "ja-hira", english_name: "Japanese", native_name: "日本語" },
    TranslateLanguage { code: "ko", english_name: "Korean", native_name: "한국어" },
    TranslateLanguage { code: "lt", english_name: "Lithuanian", native_name: "lietuvių" },
    TranslateLanguage { code: "lv", english_name: "Latvian", native_name: "latviešu" },
    TranslateLanguage { code: "mi", english_name: "Maori", native_name: "Māori" },
    TranslateLanguage { code: "nb", english_name: "Norwegian", native_name: "norsk" },
    TranslateLanguage { code: "nl", english_name: "Dutch", native_name: "Nederlands" },
    TranslateLanguage { code: "pl", english_name: "Polish", native_name: "polski" },
    TranslateLanguage { code: "pt", english_name: "Portuguese", native_name: "Português" },
    TranslateLanguage { code: "pt-br", english_name: "Portuguese", native_name: "Português" },
    TranslateLanguage { code: "ro", english_name: "Romanian", native_name: "Română" },
    TranslateLanguage { code: "ru", english_name: "Russian", native_name: "русский" },
    TranslateLanguage { code: "sk", english_name: "Slovak", native_name: "slovenčina" },
    TranslateLanguage { code: "sl", english_name: "Slovenian", native_name: "slovenščina" },
    TranslateLanguage { code: "sr", english_name: "Serbian", native_name: "српски" },
    TranslateLanguage { code: "sv", english_name: "Swedish", native_name: "svenska" },
    TranslateLanguage { code: "th", english_name: "Thai", native_name: "ไทย" },
    TranslateLanguage { code: "tr", english_name: "Turkish", native_name: "Türkçe" },
    TranslateLanguage { code: "uk", english_name: "Ukrainian", native_name: "українська" },
    TranslateLanguage { code: "vi", english_name: "Vietnamese", native_name: "Việt" },
    TranslateLanguage { code: "zh-cn", english_name: "Chinese (Simplified)", native_name: "中文（简体）" },
    TranslateLanguage { code: "zh-tw", english_name: "Chinese (Traditional)", native_name: "中文 (繁體)" },
    TranslateLanguage { code: "zu", english_name: "Zulu", native_name: "IsiZulu" },
];

/// Scratch-to-Google Translate locale code map
/// (`scratch-translate-extension-languages/index.js:40-47`).
pub const SCRATCH_TO_GOOGLE_MAP: &[(&str, &str)] = &[
    ("zh-cn", "zh"),
    ("nb", "no"),
    ("he", "iw"),
    ("es-419", "es"),
    ("pt-br", "pt"),
    ("ja-hira", "ja"),
];

/// Languages previously offered in Scratch's Translate menu that remain accepted for
/// backward compatibility (`scratch-translate-extension-languages/index.js:16-17`,
/// `scratch3_translate/index.js:233-239`).
pub const PREVIOUSLY_SUPPORTED_LANGUAGES: &[&str] = &[
    "ab", "ms", "be", "eo", "hy", "hi", "kn", "ht", "ku", "la", "mk", "ml", "mt", "mr", "mn",
    "my", "nn", "sq", "te", "uz",
];

/// Extra language-name aliases matching `scratch-translate-extension-languages/index.js:22-36, 74`
/// and common dropped-in names.
const EXTRA_NAME_ALIASES: &[(&str, &str)] = &[
    ("にほんご", "ja"),
    ("chinese (mandarin)", "zh-cn"),
    ("中文", "zh-cn"),
    ("hindi", "hi"),
    ("esperanto", "eo"),
    ("latin", "la"),
    ("portuguese (brazilian)", "pt-br"),
    ("portuguese (european)", "pt"),
    ("spanish (latin american)", "es-419"),
    ("spanish (european)", "es"),
    ("kurdish (sorani)", "ckb"),
    ("sorani", "ckb"),
];

/// Look up the Google Translate code for a Scratch locale if they differ
/// (`scratch-translate-extension-languages/index.js:40-47`).
pub fn scratch_to_google_code(scratch_code: &str) -> Option<&'static str> {
    let lower = scratch_code.to_lowercase();
    SCRATCH_TO_GOOGLE_MAP
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, v)| *v)
}

/// Look up a [`TranslateLanguage`] entry by its Scratch locale code (case-insensitive).
pub fn find_language(code: &str) -> Option<TranslateLanguage> {
    let lower = code.to_lowercase();
    TRANSLATE_LANGUAGES
        .iter()
        .copied()
        .find(|lang| lang.code == lower)
}

/// Resolve a dropped-in language name (English, native endonym, or alias) to its canonical
/// Scratch locale code (`scratch-translate-extension-languages/index.js:63-76`).
pub fn language_code_from_name(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    for lang in TRANSLATE_LANGUAGES {
        if lang.english_name.to_lowercase() == lower || lang.native_name.to_lowercase() == lower {
            return Some(lang.code);
        }
    }
    for (alias, code) in EXTRA_NAME_ALIASES {
        if *alias == lower {
            return Some(code);
        }
    }
    None
}

/// Resolve a Scratch `translate [WORDS] to [LANGUAGE]` block argument into a canonical
/// lowercase language code, defaulting to `"en"` (`scratch3_translate/index.js:222-242`).
pub fn language_code_from_arg(arg: &str) -> &'static str {
    let lower = arg.to_lowercase();

    // 1. Direct match against menuMap keys (index.js:225-227)
    if let Some(lang) = TRANSLATE_LANGUAGES.iter().find(|l| l.code == lower) {
        return lang.code;
    }

    // Also accept `ckb` (present in menuMap['en'] as Kurdish (Sorani))
    if lower == "ckb" {
        return "ckb";
    }

    // 2. Match dropped-in language name (index.js:229-231)
    if let Some(code) = language_code_from_name(&lower) {
        return code;
    }

    // 3. Previously supported language codes (index.js:237-239)
    if let Some(&prev) = PREVIOUSLY_SUPPORTED_LANGUAGES
        .iter()
        .find(|&&code| code == lower)
    {
        return prev;
    }

    // 4. Default to English (index.js:240-241)
    "en"
}

/// Resolve the viewer's Scratch locale code from an ordered preference list
/// (e.g. `[editor_locale, ...browser_languages]`), falling back to `"en"`
/// (`scratch3_translate/index.js:197-214`).
pub fn resolve_viewer_language_code<S: AsRef<str>>(viewer_languages: &[S]) -> &'static str {
    for raw in viewer_languages {
        let lower = raw.as_ref().to_lowercase();
        if let Some(lang) = TRANSLATE_LANGUAGES.iter().find(|l| l.code == lower) {
            return lang.code;
        }
    }
    "en"
}

/// Return true if `text` is non-empty and consists exclusively of ASCII digits `0-9`
/// (`scratch3_translate/index.js:250-252`: `/^\d+$/.test(args.WORDS)`).
#[inline]
pub fn is_digits_only(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Thin platform trait executing translation requests on Native (HTTP) or Web (`fetch`)
/// (`scratch3_translate/index.js:262-283`).
pub trait TranslateProvider {
    /// Translate `text` into target `language_code` (canonical Scratch code).
    fn translate(&mut self, text: &str, language_code: &str) -> Result<String, String>;
}

/// Recorded call captured by [`MockTranslateProvider`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateCall {
    pub text: String,
    pub language_code: String,
}

/// Deterministic in-memory [`TranslateProvider`] for unit tests.
#[derive(Clone, Debug, Default)]
pub struct MockTranslateProvider {
    translations: HashMap<(String, String), String>,
    calls: Vec<TranslateCall>,
    fail_with: Option<String>,
}

impl MockTranslateProvider {
    /// Create a new empty mock translate provider.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an exact `(language_code, source_text) -> translated_text` mapping.
    pub fn insert(&mut self, language_code: &str, text: &str, translated: &str) {
        self.translations.insert(
            (language_code.to_lowercase(), text.to_owned()),
            translated.to_owned(),
        );
    }

    /// Force the mock provider to fail with `err` (to verify fallback behavior).
    pub fn set_error(&mut self, err: Option<String>) {
        self.fail_with = err;
    }

    /// Return all provider invocations recorded so far.
    pub fn calls(&self) -> &[TranslateCall] {
        &self.calls
    }
}

impl TranslateProvider for MockTranslateProvider {
    fn translate(&mut self, text: &str, language_code: &str) -> Result<String, String> {
        self.calls.push(TranslateCall {
            text: text.to_owned(),
            language_code: language_code.to_owned(),
        });
        if let Some(ref err) = self.fail_with {
            return Err(err.clone());
        }
        if let Some(hit) = self
            .translations
            .get(&(language_code.to_lowercase(), text.to_owned()))
        {
            return Ok(hit.clone());
        }
        Ok(format!("[{language_code}] {text}"))
    }
}

/// Bounded in-memory LRU cache keyed by `(language_code, text)`.
#[derive(Clone, Debug)]
struct TranslationLruCache {
    capacity: usize,
    entries: HashMap<(String, String), String>,
    order: VecDeque<(String, String)>,
}

impl TranslationLruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &(String, String)) -> Option<&str> {
        if self.entries.contains_key(key) {
            if let Some(pos) = self.order.iter().position(|k| k == key) {
                self.order.remove(pos);
            }
            self.order.push_back(key.clone());
            self.entries.get(key).map(String::as_str)
        } else {
            None
        }
    }

    fn insert(&mut self, key: (String, String), value: String) {
        if self.entries.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        } else if self.entries.len() >= self.capacity
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

/// Scratch 3.0 Translate extension controller with viewer locale tracking and bounded LRU cache
/// (`scratch3_translate/index.js:39-285`).
#[derive(Clone, Debug)]
pub struct TranslateExtension {
    viewer_language_code: &'static str,
    cache: TranslationLruCache,
}

impl Default for TranslateExtension {
    fn default() -> Self {
        Self::new("en")
    }
}

impl TranslateExtension {
    /// Create a new Translate extension initialized with the viewer's locale
    /// (`scratch3_translate/index.js:40-46`).
    pub fn new(editor_locale: &str) -> Self {
        Self::with_cache_capacity(editor_locale, DEFAULT_CACHE_CAPACITY)
    }

    /// Create a Translate extension with a custom cache capacity.
    pub fn with_cache_capacity(editor_locale: &str, cache_capacity: usize) -> Self {
        let code = resolve_viewer_language_code(&[editor_locale]);
        Self {
            viewer_language_code: code,
            cache: TranslationLruCache::new(cache_capacity),
        }
    }

    /// Update the viewer language from an ordered list of preferred locales
    /// (`scratch3_translate/index.js:197-214`).
    pub fn set_viewer_languages<S: AsRef<str>>(&mut self, languages: &[S]) {
        self.viewer_language_code = resolve_viewer_language_code(languages);
    }

    /// Return the viewer's normalized Scratch language code (`scratch3_translate/index.js:197-214`).
    pub const fn viewer_language_code(&self) -> &'static str {
        self.viewer_language_code
    }

    /// Execute the `language` reporter (`getViewerLanguage`, `scratch3_translate/index.js:174-191`).
    pub fn viewer_language(&self) -> &'static str {
        find_language(self.viewer_language_code)
            .map(|l| l.native_name)
            .unwrap_or(self.viewer_language_code)
    }

    /// Number of entries currently stored in the translation cache.
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Clear all cached translations.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Execute `translate [WORDS] to [LANGUAGE]` (`scratch3_translate/index.js:249-284`).
    ///
    /// - Returns digits-only strings unchanged without invoking `provider`.
    /// - Serves repeated `(normalized_lang, words)` queries from the LRU cache.
    /// - On provider error, logs a warning and returns the original `words` (matching line 281).
    pub fn translate(
        &mut self,
        words: &str,
        language_arg: &str,
        provider: &mut dyn TranslateProvider,
    ) -> String {
        if is_digits_only(words) {
            return words.to_owned();
        }

        let lang = language_code_from_arg(language_arg);
        let cache_key = (lang.to_owned(), words.to_owned());
        if let Some(cached) = self.cache.get(&cache_key) {
            return cached.to_owned();
        }

        match provider.translate(words, lang) {
            Ok(translated) => {
                self.cache.insert(cache_key, translated.clone());
                translated
            }
            Err(err) => {
                log::warn!("error fetching translate result: {err}");
                words.to_owned()
            }
        }
    }
}
