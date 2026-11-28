//! Native headless TurboWarp runtime powered by embedded V8 (`v8` / `rusty_v8`).
//!
//! Stage 1 of the RustWarp Pure Native Edition:
//! - Embeds V8 with full JIT (Sparkplug / Maglev / TurboFan) enabled.
//! - Loads TurboWarp's `scratch-vm` (including the TurboWarp JS compiler) with minimal
//!   browser-shim globals and headless Renderer / AudioEngine stubs.
//! - Implements [`rw_bridge::Runtime`] so the Rust UI / tests can drive `scratch-vm`
//!   via [`rw_core::Command`] and receive [`rw_core::Event`] snapshots directly.

pub mod sb3;
pub mod timers;

#[cfg(not(target_arch = "wasm32"))]
mod isolate;
#[cfg(not(target_arch = "wasm32"))]
mod stage_bindings;
#[cfg(not(target_arch = "wasm32"))]
mod v8_platform;

#[cfg(not(target_arch = "wasm32"))]
pub use isolate::NativeError;

#[cfg(not(target_arch = "wasm32"))]
mod runtime_impl {
    use std::time::Duration;

    use rw_bridge::Runtime;
    use rw_core::{Command, Event, Target};
    use serde_json::Value;

    use crate::isolate::{NativeError, V8Host};

    /// Headless V8 + TurboWarp `scratch-vm` implementation of [`rw_bridge::Runtime`].
    pub struct NativeRuntime {
        host: V8Host,
        stage_rect: Option<[f32; 4]>,
        last_error: Option<NativeError>,
    }

    impl NativeRuntime {
        /// Create a new V8 isolate with browser shims and TurboWarp `scratch-vm` loaded.
        pub fn new() -> Result<Self, NativeError> {
            Ok(Self {
                host: V8Host::new()?,
                stage_rect: None,
                last_error: None,
            })
        }

        /// Load an `.sb3` archive synchronously (pumping microtasks/timers until settled).
        pub fn load_project_sync(&mut self, sb3_bytes: &[u8]) -> Result<(), NativeError> {
            self.host.load_project_bytes(sb3_bytes.to_vec())?;
            self.host.wait_project_loaded(Duration::from_secs(30))
        }

        /// Pump due timers and V8 microtasks.
        pub fn pump(&mut self) -> Result<(), NativeError> {
            self.host.pump()
        }

        /// Execute a single `vm.runtime._step()` tick and return active thread count.
        pub fn step(&mut self) -> Result<usize, NativeError> {
            self.host.step()
        }

        /// Execute `count` ticks inside a single V8 call and emit a target snapshot.
        pub fn step_n(&mut self, count: u32) -> Result<usize, NativeError> {
            self.host.step_n(count)
        }

        /// Force a `TargetsUpdate` event to be emitted on the queue.
        pub fn emit_targets_snapshot(&mut self) -> Result<(), NativeError> {
            self.host.emit_targets_snapshot()
        }

        /// Current number of active `scratch-vm` threads.
        pub fn active_thread_count(&mut self) -> Result<usize, NativeError> {
            self.host.active_thread_count()
        }

        /// Whether TurboWarp's JS compiler is enabled in this VM.
        pub fn compiler_enabled(&mut self) -> Result<bool, NativeError> {
            self.host.compiler_enabled()
        }

        /// Read a variable or list value from the stage (`target = None`) or a named/id sprite.
        pub fn get_variable(
            &mut self,
            target: Option<&str>,
            var_name: &str,
        ) -> Result<Value, NativeError> {
            let json = self.host.get_variable_json(target, var_name)?;
            serde_json::from_str(&json).map_err(|e| NativeError::InvalidJson(e.to_string()))
        }

        /// Read a [`rw_core::Target`] snapshot for a given target ID/name (or editing target if `None`).
        pub fn get_target(&mut self, target: Option<&str>) -> Result<Option<Target>, NativeError> {
            let json = self.host.get_target_json(target)?;
            serde_json::from_str(&json).map_err(|e| NativeError::InvalidJson(e.to_string()))
        }

        /// Evaluate a JS expression with `(vm, runtime)` in scope and return its JSON value.
        pub fn eval_json(&mut self, expr: &str) -> Result<Value, NativeError> {
            let json = self.host.eval_json(expr)?;
            serde_json::from_str(&json).map_err(|e| NativeError::InvalidJson(e.to_string()))
        }

        /// Convenience helper for sending a `Command::Raw` call.
        pub fn send_raw(&mut self, method: &str, args: Value) {
            self.send(Command::Raw {
                method: method.to_string(),
                args_json: args.to_string(),
            });
        }

        /// Returns the last internal error from [`Runtime::send`] / [`Runtime::poll`], if any.
        pub fn take_last_error(&mut self) -> Option<NativeError> {
            self.last_error.take()
        }

        /// Last stage rectangle set via [`Runtime::set_stage_rect`].
        pub fn stage_rect(&self) -> Option<[f32; 4]> {
            self.stage_rect
        }

        /// Flush any pending batched JS renderer commands into the Rust [`rw_stage_render::StageRenderer`].
        pub fn flush_stage_commands(&mut self) -> Result<(), NativeError> {
            self.host.flush_stage_commands()
        }

        /// Direct immutable access to the Rust [`rw_stage_render::StageRenderer`] backing this VM.
        pub fn stage_renderer(&self) -> &rw_stage_render::StageRenderer {
            self.host.stage_renderer()
        }

        /// Direct mutable access to the Rust [`rw_stage_render::StageRenderer`] backing this VM,
        /// allowing native `rw-app` to render directly via `GpuStageRenderer` on egui's `wgpu::Device`.
        pub fn stage_renderer_mut(&mut self) -> &mut rw_stage_render::StageRenderer {
            self.host.stage_renderer_mut()
        }

        /// Render the current stage frame to an RGBA8 pixel buffer (`native_width * native_height * 4`).
        pub fn render_stage_rgba(&mut self) -> Vec<u8> {
            self.host.render_stage_rgba()
        }
    }

    impl Runtime for NativeRuntime {
        fn send(&mut self, cmd: Command) {
            let result = match cmd {
                Command::LoadProject { bytes } => self
                    .host
                    .load_project_bytes(bytes)
                    .and_then(|()| self.host.wait_project_loaded(Duration::from_secs(30))),
                other => match serde_json::to_string(&other) {
                    Ok(json) => self
                        .host
                        .send_command_json(&json)
                        .and_then(|()| self.host.pump()),
                    Err(err) => Err(NativeError::InvalidJson(err.to_string())),
                },
            };
            if let Err(err) = result {
                log::error!("[rw-native-runtime] send error: {err}");
                self.last_error = Some(err);
            }
        }

        fn poll(&mut self) -> Vec<Event> {
            if let Err(err) = self.host.pump() {
                log::error!("[rw-native-runtime] poll pump error: {err}");
                self.last_error = Some(err);
            }
            self.host.drain_events()
        }

        fn set_stage_rect(&mut self, rect: Option<[f32; 4]>) {
            self.stage_rect = rect;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use runtime_impl::NativeRuntime;
