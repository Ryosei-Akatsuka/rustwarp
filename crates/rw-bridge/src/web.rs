//! `window.rustwarpHost` との接続。JS 側の契約は docs/bridge.md を参照。

use rw_core::{Command, Event};
use serde_json::value::RawValue;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};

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
        Some(Self {
            host: host.dyn_into().ok()?,
        })
    }

    fn call(&self, name: &str, arg: &JsValue) -> Option<JsValue> {
        let f = js_sys::Reflect::get(&self.host, &JsValue::from_str(name)).ok()?;
        let f: js_sys::Function = f.dyn_into().ok()?;
        match f.call1(&self.host, arg) {
            Ok(value) => Some(value),
            Err(error) => {
                log::error!("rustwarpHost.{name} failed: {error:?}");
                None
            }
        }
    }
}

/// Wake the application when a host event arrives between egui frames.
pub fn wake_on_events(repaint: impl Fn() + 'static) {
    if let Some(runtime) = WebRuntime::connect() {
        let callback: Closure<dyn Fn()> = Closure::own_aborting(repaint);
        runtime.call("setEventCallback", &callback.into_js_value());
    }
}

impl super::Runtime for WebRuntime {
    fn send(&mut self, cmd: Command) {
        if let Ok(json) = serde_json::to_string(&cmd) {
            self.call("send", &JsValue::from_str(&json));
        }
    }
    fn poll(&mut self) -> Vec<Event> {
        let Some(json) = self
            .call("poll", &JsValue::UNDEFINED)
            .and_then(|v| v.as_string())
        else {
            return Vec::new();
        };
        let pending: Vec<&RawValue> = match serde_json::from_str(&json) {
            Ok(events) => events,
            Err(error) => {
                log::error!("Invalid runtime event batch: {error}");
                return Vec::new();
            }
        };
        pending
            .into_iter()
            .filter_map(|raw| match serde_json::from_str(raw.get()) {
                Ok(event) => Some(event),
                Err(error) => {
                    log::warn!("Skipping runtime event: {error}");
                    None
                }
            })
            .collect()
    }
    fn set_stage_rect(&mut self, rect: Option<[f32; 4]>) {
        let json = serde_json::to_string(&rect).unwrap_or_default();
        self.call("setStageRect", &JsValue::from_str(&json));
    }
}
