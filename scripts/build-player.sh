#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# The standalone Rust player and benchmark worker are local test assets only.
out=target/player-tests
mkdir -p "$out"
cargo build --locked --profile player --target wasm32-unknown-unknown -p resfx-player
wasm-bindgen --target web --no-typescript --out-name rust-player --out-dir "$out" \
  target/wasm32-unknown-unknown/player/resfx_player.wasm
cp web/resfx.js tests/player-worker.js "$out/"
cp -R samples/patches "$out/"
