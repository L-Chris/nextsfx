# Play a patch in a game

[resfx](../README.md) · [简体中文](PLAYBACK.zh-CN.md) · [Export a patch](EDITOR.md)

A `.sfx` patch stores the parameters and random seed needed to synthesize a sound. Ship it with one shared player. At runtime you can leave out the original recording, editor and fitting code.

## JavaScript

Put [resfx.js](../web/resfx.js), [button.sfx](../samples/patches/button.sfx) and this HTML file in the same directory and serve it over HTTP. The player is a single ES module with no dependencies or WebAssembly. The first click creates an audio buffer. Subsequent clicks reuse it and can overlap.

```html
<button id="play" disabled>Play</button>
<script type="module">
  import { loadSfx, playSfx } from './resfx.js'

  const play = document.querySelector('#play')
  const response = await fetch('./button.sfx')
  if (!response.ok) throw Error('Could not load button.sfx')
  const bytes = await response.arrayBuffer()
  let audio, buffer

  play.onclick = async () => {
    audio ??= new AudioContext()
    await audio.resume()
    buffer ??= loadSfx(audio, bytes)
    playSfx(audio, buffer)
  }
  play.disabled = false
</script>
```

- `render(bytes)` accepts a `Uint8Array` or `ArrayBuffer` and returns mono 24 kHz PCM as a `Float32Array`. Invalid patches throw a `RangeError`. You can render a large sound library in a worker.
- `loadSfx(context, bytes)` creates a reusable `AudioBuffer`.
- `playSfx(context, buffer, output)` returns an `AudioBufferSourceNode` you can stop. Omit `output` to use the context’s default destination.

## Rust

Use the core crate with its default JSON feature disabled for a standard-library-only build. Adjust the path to your checkout.

```toml
[dependencies]
tinysfx-core = { path = "../resfx/crates/core", default-features = false }
```

```rust
use tinysfx_core::{decode, synthesize};

fn render_sfx(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let patch = decode(bytes)?;
    Ok(synthesize(&patch))
}
```

Send the resulting mono 24 kHz samples to your mixer. With the same build, patch and seed, synthesis is repeatable. Floating-point rounding can vary across platforms.

See the [playback-only Rust WASM module](../crates/player), [browser benchmarks](PLAYERS.md) (Chinese) and [timings by sound](players.csv).
