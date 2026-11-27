//! `window.rustwarpHost` との接続。JS 側の契約は docs/bridge.md を参照。
//! TODO(bridge 担当): JS ホストの実装に合わせて仕上げる。

use rw_core::{Command, Event};
use wasm_bindgen::{JsCast, JsValue};

pub struct WebRuntime {
    host: js_sys::Object,
}

impl WebRuntime {
    pub fn connect() -> Option<Self> {
        let window = web_sys::window()?;
        let host = js_sys::Reflect::get(&window, &JsValue::from_str("rustwarpHost")).ok()?;
        if host.is_undefined() {
            return None;
        }
        Some(Self { host: host.dyn_into().ok()? })
    }

    fn call(&self, name: &str, arg: &JsValue) -> Option<JsValue> {
        let f = js_sys::Reflect::get(&self.host, &JsValue::from_str(name)).ok()?;
        let f: js_sys::Function = f.dyn_into().ok()?;
        f.call1(&self.host, arg).ok()
    }
}

impl super::Runtime for WebRuntime {
    fn send(&mut self, cmd: Command) {
        if let Ok(json) = serde_json::to_string(&cmd) {
            self.call("send", &JsValue::from_str(&json));
        }
    }
    fn poll(&mut self) -> Vec<Event> {
        self.call("poll", &JsValue::UNDEFINED)
            .and_then(|v| v.as_string())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    fn set_stage_rect(&mut self, rect: Option<[f32; 4]>) {
        let json = serde_json::to_string(&rect).unwrap_or_default();
        self.call("setStageRect", &JsValue::from_str(&json));
    }
}
