# Developing resfx

[resfx](../README.md) · [简体中文](DEVELOPMENT.zh-CN.md) · [Playback integration](PLAYBACK.md)

## Build locally

Run these commands at the repository root with stable Rust (edition 2024), Bash and Python 3. Match the wasm-bindgen CLI version to [Cargo.lock](../Cargo.lock).

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
bash scripts/build-web.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/site
```

Open [the local editor](http://127.0.0.1:8000/). The [build script](../scripts/build-web.sh) recreates `target/site`, including the WASM module and the [sample catalog](../scripts/catalog.py). Rebuild and refresh after changes. Use HTTP so module workers and audio files load correctly.

## How fitting works

1. The [web editor](../web) runs the [Rust WASM bindings](../crates/web) in workers. The [inverse library](../crates/inverse) works on mono 24 kHz samples.
2. [Spectral analysis](../crates/inverse/src/analysis.rs) tracks fast sweeps with short windows. [Longer windows](../crates/inverse/src/texture.rs) help identify stable tones. [Pitch tracking](../crates/inverse/src/pitch.rs) follows slides, vibrato and related harmonics. The solver tests combinations of tones, filtered noise and short transients.
3. The [allocator](../crates/inverse/src/allocate.rs) estimates how much each additional byte improves the fit. Unevenly spaced points preserve bends in a curve. The [core library](../crates/core) encodes the patch and synthesizes it from quantized parameters.
4. The [optimizer](../crates/inverse/src/fit.rs) keeps the lowest-scoring candidate as it adjusts individual parameters and groups. [Loss weights](../crates/inverse/src/loss.rs) cover multiresolution spectra, log magnitude, envelopes, band energy, transients, modulation, spectral shape, level, frequency shifts and texture. A larger budget gives the solver more options but may need more iterations.

The SFX budget covers the 16-byte header and every layer. It stores no waveform, spectrum or file path. The [binary specification](../crates/core/FORMAT.md) (Chinese) lists field sizes and quantization. The [JavaScript player](../web/resfx.js) and [Rust WASM player](../crates/player) decode the same files.

## Verify a change

```sh
cargo test --locked --workspace
cargo test --locked -p tinysfx-core --no-default-features
cargo run --release --locked -p resfx-check -- 500
```

The last command fits seven samples at all three budgets. A separate process reconstructs WAVs from the exported patches. Inspect the WAV, SFX, JSON and measurements in `target/listen/`.

For browser checks, build the editor first. In a Python virtual environment run the following commands. The [tests](../tests) start their own local HTTP server.

```sh
python -m pip install playwright==1.66.1
python -m playwright install chromium webkit
python tests/browser.py
python tests/browser.py --browser webkit
python tests/browser.py --full
python tests/browser.py --game
bash scripts/build-player.sh
python tests/players.py
```

The default checks cover playback, import, editing, export, language selection and layout. `--full` adds 10-second clips and the seven examples at all three budgets. `--game` fits all 125 Archmage samples. The last two commands build and measure the standalone players.

## Measurements

- [Fitting report](REPORT.md) (Chinese) · [42-clip comparison](matching.csv) · [Native Rust results](results.csv). Use the same loss function when comparing versions.
- [Playback report](PLAYERS.md) (Chinese) · [Synthesis times](players.csv) · [Startup times](startup.csv). Measure playback separately from fitting.
