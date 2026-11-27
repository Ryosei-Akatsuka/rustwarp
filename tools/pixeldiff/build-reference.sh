#!/bin/sh
set -eu

commit=28132778f766e97d1cc7553bc5e4f269c6737bb8
source_checkout=${TURBOWARP_CHECKOUT:-/Users/dia/.t3/projects/rustwarp/reference/scratch-gui}
cd "$(dirname "$0")"
mkdir -p out
build_dir="$(pwd)/out/scratch-gui"
archive="$(mktemp)"
trap 'rm -f "$archive"' EXIT HUP INT TERM
git -C "$source_checkout" archive --output="$archive" "$commit"
rm -rf "$build_dir"
mkdir "$build_dir"
tar -xf "$archive" -C "$build_dir"
cd "$build_dir"
NODE_ENV=development npm ci
NODE_ENV=development SOURCEMAP=false npm run build
printf '%s\n' "$commit" > .pixel-reference-commit
