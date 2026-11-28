#!/bin/sh
set -eu

cd "$(dirname "$0")"
bindgen=${WASM_BINDGEN:-wasm-bindgen}
wasm_opt=${WASM_OPT:-$(command -v wasm-opt 2>/dev/null || true)}
no_pixeltest=${RUSTWARP_NO_PIXELTEST:-0}
mode=--release

for arg in "$@"; do
    case "$arg" in
        --release|--debug|--watch) mode=$arg ;;
        --no-pixeltest) no_pixeltest=1 ;;
        *) echo "Usage: $0 [--release | --debug | --watch] [--no-pixeltest]" >&2; exit 2 ;;
    esac
done

feature_args=""
if [ "$no_pixeltest" = 1 ]; then
    feature_args="--no-default-features"
fi

build() {
    profile=debug
    if [ "${1:-}" = --release ]; then
        profile=release
        RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128,+bulk-memory,+nontrapping-fptoint,+sign-ext" \
            cargo build --locked --target wasm32-unknown-unknown -p rw-app --lib --release $feature_args || return $?
    else
        # Keep Cargo's debug dependencies, but remove DWARF from the final app
        # before wasm-bindgen reads it.
        cargo rustc --locked --target wasm32-unknown-unknown -p rw-app --lib $feature_args -- -C strip=debuginfo || return $?
    fi
    target_dir=$(cargo metadata --locked --no-deps --format-version 1 |
        node -p 'JSON.parse(require("node:fs").readFileSync(0, "utf8")).target_directory')
    "$bindgen" --target web --out-dir pkg "$target_dir/wasm32-unknown-unknown/$profile/rw_app.wasm"
    if [ "$profile" = release ] && [ -n "$wasm_opt" ] && [ -x "$wasm_opt" ]; then
        "$wasm_opt" -O3 \
            --enable-simd \
            --enable-bulk-memory \
            --enable-nontrapping-float-to-int \
            --enable-sign-ext \
            -o pkg/rw_app_bg.wasm.opt pkg/rw_app_bg.wasm
        mv pkg/rw_app_bg.wasm.opt pkg/rw_app_bg.wasm
    fi
    if [ "$profile" = release ]; then
        gzip -9 -c pkg/rw_app_bg.wasm > pkg/rw_app_bg.wasm.gz
    else
        gzip -1 -c pkg/rw_app_bg.wasm > pkg/rw_app_bg.wasm.gz
    fi
}

case "$mode" in
    --release) build --release ;;
    --debug) build ;;
    --watch)
        # Rebuild when Rust sources, manifests, or the workspace lockfile change.
        while :; do
            stamp=$(find ../crates ../Cargo.toml ../Cargo.lock -type f \( -name '*.rs' -o -name 'Cargo.toml' -o -name 'Cargo.lock' \) -exec cksum {} + | cksum)
            if [ "$stamp" != "${previous_stamp:-}" ]; then
                previous_stamp=$stamp
                build || true
            fi
            sleep 1
        done
        ;;
esac
