use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::Value;

type Messages = HashMap<String, String>;

static ENGLISH: LazyLock<Messages> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/en.json")).unwrap_or_default());

static TRANSLATIONS: LazyLock<HashMap<String, Messages>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/translations.json")).unwrap_or_default()
});

#[derive(Default)]
pub struct Locale {
    name: String,
    base: String,
    addons: Messages,
}

impl Locale {
    pub fn set(&mut self, locale: &str) {
        let name = locale.to_ascii_lowercase();
        if self.name == name {
            return;
        }
        self.base = name.split('-').next().unwrap_or("en").to_owned();
        self.name = name;
        let json = addon_messages(&self.name).or_else(|| addon_messages(&self.base));
        self.addons = json
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
    }

    pub fn label<'a>(&'a self, key: &'a str) -> &'a str {
        TRANSLATIONS
            .get(&self.name)
            .or_else(|| TRANSLATIONS.get(&self.base))
            .and_then(|msgs| msgs.get(key))
            .or_else(|| ENGLISH.get(key))
            .map_or(key, String::as_str)
    }

    pub fn addon<'a>(&'a self, id: &str, key: &str, original: &'a str) -> &'a str {
        self.addons
            .get(&format!("{id}/@{key}"))
            .map_or(original, String::as_str)
    }
}

pub fn display_value(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(value) => Cow::Borrowed(value),
        _ => Cow::Owned(value.to_string()),
    }
}

fn addon_messages(locale: &str) -> Option<&'static str> {
    Some(match locale {
        "de" => include_str!("../assets/locales/de.json"),
        "es" => include_str!("../assets/locales/es.json"),
        "fi" => include_str!("../assets/locales/fi.json"),
        "fr" => include_str!("../assets/locales/fr.json"),
        "hu" => include_str!("../assets/locales/hu.json"),
        "it" => include_str!("../assets/locales/it.json"),
        "ja" => include_str!("../assets/locales/ja.json"),
        "ko" => include_str!("../assets/locales/ko.json"),
        "nl" => include_str!("../assets/locales/nl.json"),
        "pl" => include_str!("../assets/locales/pl.json"),
        "pt" => include_str!("../assets/locales/pt.json"),
        "ro" => include_str!("../assets/locales/ro.json"),
        "ru" => include_str!("../assets/locales/ru.json"),
        "sl" => include_str!("../assets/locales/sl.json"),
        "tr" => include_str!("../assets/locales/tr.json"),
        "zh-cn" => include_str!("../assets/locales/zh-cn.json"),
        "zh-tw" => include_str!("../assets/locales/zh-tw.json"),
        _ => return None,
    })
}
