#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/site
mkdir -p "$out/samples"
RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --release --target wasm32-unknown-unknown -p nextsfx-web
wasm-bindgen --target web --no-typescript --out-name engine --out-dir "$out" \
  target/wasm32-unknown-unknown/release/nextsfx_web.wasm
cp web/*.html web/*.js web/*.css LICENSE "$out/"
cp samples/*.wav samples/README.md "$out/samples/"
touch "$out/.nojekyll"
