//! TurboWarp / scratch-l10n の翻訳文字列。
//! TODO(i18n 担当): scratch-gui と scratch-l10n のメッセージを取り込み、全ロケールに対応する。

use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    Ja,
}

static LOCALE: AtomicUsize = AtomicUsize::new(0);

pub fn set_locale(l: Locale) {
    LOCALE.store(l as usize, Ordering::Relaxed);
}

pub fn locale() -> Locale {
    match LOCALE.load(Ordering::Relaxed) {
        1 => Locale::Ja,
        _ => Locale::En,
    }
}

/// メッセージ ID（scratch-gui の `gui.menuBar.file` など）から文字列を引く。
/// 見つからなければ `default` を返す。
pub fn t(id: &str, default: &'static str) -> String {
    let _ = id;
    default.to_string()
}
