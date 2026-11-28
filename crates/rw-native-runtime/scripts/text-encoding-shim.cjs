// Use the V8 host's native Rust-backed TextEncoder / TextDecoder globals.
module.exports = {
    get TextEncoder() { return globalThis.TextEncoder; },
    get TextDecoder() { return globalThis.TextDecoder; },
};
