# 在游戏中播放音效

[resfx](../README.zh-CN.md) · [English](PLAYBACK.md) · [从编辑器导出](EDITOR.zh-CN.md)

`.sfx` 保存合成声音需要的参数和随机种子。游戏只需携带参数文件和一份共用的播放器，无需原始录音、编辑器或逆向拟合代码。

## JavaScript

把 [resfx.js](../web/resfx.js)、[button.sfx](../samples/patches/button.sfx) 和下面的 HTML 文件放在同一目录，通过 HTTP 访问。播放器是单文件 ES 模块，不依赖第三方包或 WebAssembly。第一次点击时生成音频缓冲区，之后重复使用，支持多个声音重叠播放。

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

- `render(bytes)` 接受 `Uint8Array` 或 `ArrayBuffer`，返回 24 kHz 单声道 PCM，类型为 `Float32Array`。参数文件无效时抛出 `RangeError`。素材较多时，可以放进 Worker 预先合成。
- `loadSfx(context, bytes)` 生成可重复使用的 `AudioBuffer`。
- `playSfx(context, buffer, output)` 返回可停止的 `AudioBufferSourceNode`。省略 `output` 时使用音频上下文的默认输出。

## Rust

关闭默认的 JSON 特性后，核心库只依赖 Rust 标准库。请根据项目目录调整相对路径。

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

将返回的 24 kHz 单声道浮点采样交给游戏混音器。同一构建中，相同参数和种子可重复合成，跨平台可能存在浮点舍入差异。

另见[仅用于播放的 Rust WASM 模块](../crates/player)、[浏览器播放性能报告](PLAYERS.md)和[逐段耗时](players.csv)。
