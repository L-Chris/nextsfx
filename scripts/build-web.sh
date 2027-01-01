#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/site
mkdir -p "$out/samples"
RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --release --target wasm32-unknown-unknown -p nextsfx-web
wasm-bindgen --target web --no-typescript --out-name engine --out-dir "$out" \
  target/wasm32-unknown-unknown/release/nextsfx_web.wasm
cp web/*.html web/*.js web/*.css LICENSE "$out/"
mkdir -p "$out/pairs"
cp samples/pairs/*.sfx samples/pairs/index.json "$out/pairs/"
cp samples/*.wav samples/README.md "$out/samples/"
mkdir -p "$out/samples/archmage"
cp samples/archmage/*.wav "$out/samples/archmage/"
python3 scripts/catalog.py
touch "$out/.nojekyll"
