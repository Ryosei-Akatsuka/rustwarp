//! wasm-bindgen exports for externally delivered i18n locale packs and paint fonts.

use std::cell::{Cell, RefCell};

use wasm_bindgen::prelude::wasm_bindgen;

thread_local! {
    static REPAINT_CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    static LOCALE_INSTALLED: Cell<bool> = const { Cell::new(false) };
    static PAINT_VISIBLE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn register_repaint_ctx(ctx: egui::Context) {
    set_paint_visible(false);
    REPAINT_CTX.with(|slot| {
        *slot.borrow_mut() = Some(ctx);
    });
}

pub(crate) fn set_paint_visible(visible: bool) {
    PAINT_VISIBLE.set(visible);
}

pub(crate) fn take_locale_installed() -> bool {
    LOCALE_INSTALLED.with(|flag| flag.replace(false))
}

fn request_repaint() {
    REPAINT_CTX.with(|slot| {
        if let Some(ctx) = slot.borrow().as_ref() {
            ctx.request_repaint();
        }
    });
}

/// Installs externally fetched `gui`, `blocks`, and `addons` binary tables for `lang`
/// and schedules an immediate UI repaint.
#[wasm_bindgen]
pub fn install_locale_pack(lang: &str, gui: Vec<u8>, blocks: Vec<u8>, addons: Vec<u8>) {
    rw_i18n::install_locale_pack(lang, gui, blocks, addons);
    LOCALE_INSTALLED.with(|flag| flag.set(true));
    request_repaint();
}

/// Returns `true` when translation tables for `lang` are already loaded in memory.
#[wasm_bindgen]
pub fn has_locale_pack(lang: &str) -> bool {
    rw_i18n::has_locale_pack(lang)
}

/// Installs an externally fetched costume font and repaints the costume editor if visible.
#[wasm_bindgen]
pub fn install_paint_font(name: &str, bytes: Vec<u8>) {
    rw_paint::install_paint_font(name, bytes);
    if PAINT_VISIBLE.get() {
        request_repaint();
    }
}

/// Serializes GUI/extension messages for `lang` as JSON for `vm.setLocale`.
#[wasm_bindgen]
pub fn vm_locale_messages_json(lang: &str) -> String {
    rw_i18n::Locale::from_code(lang)
        .map(rw_i18n::vm_locale_messages_json)
        .unwrap_or_else(|| "{}".to_owned())
}
