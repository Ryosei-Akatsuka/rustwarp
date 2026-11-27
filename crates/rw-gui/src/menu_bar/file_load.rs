//! 「Load from your computer」のファイル選択。
//!
//! - native: `rfd` のネイティブダイアログで `.sb3` を選び、`Command::LoadProject` を送る
//! - wasm32: 隠し `<input type="file">` を開き、選択されたファイルを非同期で読み込む。
//!   読み込み完了は `take_pending()` で毎フレーム拾う。

use rw_bridge::Runtime;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_and_load(rt: &mut dyn Runtime) {
    let picked = rfd::FileDialog::new()
        .add_filter("Scratch 3 project", &["sb3"])
        .add_filter("All files", &["*"])
        .pick_file();
    let Some(path) = picked else { return };
    match std::fs::read(&path) {
        Ok(bytes) => rt.send(rw_core::Command::LoadProject { bytes }),
        Err(error) => log::warn!("failed to read {}: {error}", path.display()),
    }
}

/// 選択されたファイルのバイト列。毎フレーム呼ぶ。
pub(crate) fn take_pending() -> Vec<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    {
        PENDING.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Vec::new()
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PENDING: std::cell::RefCell<Vec<Vec<u8>>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn pick_and_load(_rt: &mut dyn Runtime) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(element) = document.create_element("input") else {
        return;
    };
    let Ok(input) = element.dyn_into::<web_sys::HtmlInputElement>() else {
        return;
    };
    input.set_type("file");
    input.set_accept(".sb3");
    let _ = input.style().set_property("display", "none");

    let reader = input.clone();
    let on_change = Closure::<dyn FnMut()>::new(move || {
        let Some(files) = reader.files() else { return };
        let Some(file) = files.get(0) else { return };
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                return;
            };
            let array = js_sys::Uint8Array::new(&buffer);
            let mut bytes = vec![0u8; array.length() as usize];
            array.copy_to(&mut bytes);
            PENDING.with(|queue| queue.borrow_mut().push(bytes));
        });
    });
    input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();

    if let Some(body) = document.body() {
        let _ = body.append_child(input.as_ref());
    }
    input.click();
}
