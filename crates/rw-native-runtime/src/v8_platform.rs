//! Process-wide one-time initialization of the V8 platform.

use std::sync::Once;

static V8_INIT: Once = Once::new();

/// Initialize V8's default platform and engine exactly once per process.
///
/// Safe to call repeatedly from any thread or test; V8 remains initialized
/// for the lifetime of the process so isolates can be created and dropped freely.
pub fn ensure_v8_initialized() {
    V8_INIT.call_once(|| {
        // 0 = let V8 choose the optimal background thread pool size for JIT compilation.
        let platform = v8::new_default_platform(0, false).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}
