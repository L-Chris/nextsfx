#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/site
# Stage a fresh site so removed assets cannot survive an incremental build.
rm -rf -- "$out"
mkdir -p "$out/samples"
RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --release --target wasm32-unknown-unknown -p resfx-web
wasm-bindgen --target web --no-typescript --out-name engine --out-dir "$out" \
  target/wasm32-unknown-unknown/release/resfx_web.wasm
cp web/*.html web/*.js web/*.css LICENSE "$out/"
cp -R samples/patches "$out/"
cp samples/*.wav samples/README.md "$out/samples/"
mkdir -p "$out/samples/archmage"
cp samples/archmage/*.wav "$out/samples/archmage/"
python3 scripts/catalog.py
touch "$out/.nojekyll"
