# resfx

<a href="https://linux.do"><img src="https://img.shields.io/badge/LINUX-DO-FFB003.svg" alt="LINUX DO"></a>

> [!IMPORTANT]
> **初版由 Qwen 4 开发**。SFX 逆向算法、合成器和对比页由 Codex 开发。

**[在线打开 resfx](https://l-chris.github.io/resfx/)** · [原声与合成对比](https://l-chris.github.io/resfx/compare.html#archmage/charge) · [样本来源](samples/README.md) · [测试报告](docs/REPORT.md) · [SFX 格式](crates/core/FORMAT.md)

把 0.1 到 10 秒的 WAV 或 MP3 音效拟合成可编辑的正弦、噪声和瞬态参数。网页通过 WebAssembly 运行 Rust 算法，音频留在浏览器里。导出的 `.sfx` 只含参数，在另一台设备上也可以独立合成。

## 在浏览器里试听

页面按浏览器偏好顺序选择中文或英文，都不匹配时使用英文。页首显示当前语言。手动切换中文或 English 后，浏览器会记住选择。切换语言保留当前音效、参数和拟合进度。

1. 打开页面后默认运行「激光射击」。可选择「示例」中的七段基准音效、切换到「大魔法师」的 125 段游戏音效，或选择、拖入本地 WAV / MP3。支持分组筛选和中英文名称、文件名搜索。手机上可以横向滑动音效列表。
2. 切换 **256 B / 1 KB / 4 KB**，网页会按新预算重新拟合。默认迭代 **500** 轮，也可以选择 **200** 或 **1000** 轮，再点「开始拟合」。点击「停止优化」或按 Esc 可保留已收到的最佳解。
3. 点击「播放原声」和「播放合成」，用 **A/B** 在相同位置切换。点波形跳转，点循环图标反复试听。快捷键 A 和 B 分别控制原声和合成，S 切换，L 循环。
4. 「频谱对比」按对数频率显示平均幅度，「拟合损失」显示每轮最佳值。所有分量共同发声。右侧选择要编辑的分量，可以拖动包络、调整频率或修改瞬态的位置、起音和释放。纹理噪声旁的「调制」可切换到速率、深度、相位和带通模式。
5. 从右上角导出二进制参数、JSON 或 16 位合成 WAV。重新打开页面，直接导入 `.sfx` 或 JSON 即可独立试听和编辑。导入新文件、切换示例或重新拟合会替换当前结果，请先保存需要的修改。

「音效对比」提供 34 组预先拟合的样例，统一使用 1 KB 和 500 轮。打开[余烬](https://l-chris.github.io/resfx/compare.html#archmage/embers)、[落雪](https://l-chris.github.io/resfx/compare.html#archmage/snow)、[鹰啸](https://l-chris.github.io/resfx/compare.html#archmage/call_eagle)或[狼嚎](https://l-chris.github.io/resfx/compare.html#archmage/call_wolf)，可以在同一播放位置切换原声与合成，查看实际参数大小、压缩倍数和拟合误差。

MP3（最多 2 MiB）使用浏览器原生解码，音频不会上传。对带有效 [Xing / Info 和编码延迟信息](https://github.com/FFmpeg/FFmpeg/blob/master/libavformat/mp3dec.c)的文件，会检查浏览器是否保留了填充并按需裁剪。没有可用标记的文件以实际解码时长为准。压缩倍数使用导入文件的实际大小。

编辑器需要支持 WebAssembly SIMD、模块化 Web Worker 和 Web Audio 的现代浏览器。应用不依赖账号或计算服务器。页面本身和公开测试样本由 GitHub Pages 提供。

## 在游戏里播放 SFX

下载单文件 [resfx.js](https://l-chris.github.io/resfx/resfx.js) 并与导出的音效一起托管。模块不依赖 WASM、编辑器、原始音频或第三方包。下面的代码在用户点击时解锁 Web Audio，只生成一次缓冲区，之后复用它。可在有 `<button id="play">播放</button>` 的页面中使用。

```html
<script type="module">
  import { loadSfx, playSfx } from './resfx.js'
  const clip = await fetch('./button.sfx')
  if (!clip.ok) throw Error('Could not load button.sfx')
  const bytes = await clip.arrayBuffer()
  let audio, buffer
  document.querySelector('#play').onclick = async () => {
    audio ??= new AudioContext()
    await audio.resume()
    buffer ??= loadSfx(audio, bytes)
    playSfx(audio, buffer)
  }
</script>
```

`render(bytes)` 接受 Uint8Array 或 ArrayBuffer，返回 24 kHz 单声道 Float32Array，也可直接在 Worker 内调用。遇到非法 SFX 会抛出 RangeError。`loadSfx(context, bytes)` 返回 AudioBuffer，`playSfx(context, buffer, output)` 返回可停止的 AudioBufferSourceNode。多个声音可以同时播放。大量素材建议预加载并在 Worker 中合成，减少首次点击时的等待。

编辑器使用 Rust + WASM 分析与合成。两套播放器的本地测量方法和实测结果见[播放性能报告](docs/PLAYERS.md)。

## 本地 Web 开发

需要稳定版 Rust（2024 edition）、Python 3 和与锁文件匹配的 wasm-bindgen CLI。构建只生成网站文件。

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
bash scripts/build-web.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/site
```

在浏览器打开 [localhost:8000](http://localhost:8000/)。修改代码后重新运行构建脚本并刷新。请通过 HTTP 访问，以便浏览器能加载工作线程、WASM 和样本。

## 方法与限制

输入统一为 24 kHz 单声道。优化器在 Web Worker 中生成多组候选，通过量化、合成、评分和坐标搜索保留历史最佳结果。

- **自适应预算**按每多用一个字节可减小的估计误差，决定保留哪些分量和曲线细节。最终决策使用量化后实际合成的声音。
- **分离音调、噪声和瞬态**。短窗跟踪扫频，长窗寻找稳定音调。提取剩余能量中的频带和短促冲击，比较多种组合。
- **连续音高跟踪**在对数频率网格上搜索连续的滑音与颤音，比较单声部及共享基频的多条谐波。导出时仍然是可独立编辑的正弦曲线。
- **噪声分频**尝试多组截止频率，依据合成器带通滤波器的功率响应联合估计各带包络，单独微调低切、高切和整体电平。
- **非均匀控制点**让曲线在转折处保留更多点，在平稳段减小开销。
- **拟合损失**在多分辨率 STFT、对数幅度、包络、频带能量、调制和瞬态之外，比较长期频谱形状、整体 RMS 电平、能量沿频率轴的偏移和分频带纹理统计。权重见 [LossWeights](crates/inverse/src/loss.rs)。不同版本的分数需要用同一个评分器复评，详见 [42 段对照结果](docs/REPORT.md)。
- **持续纹理**用可选的陡峭带通与振幅调制表现窄带噪声、颤动和持续音。节奏不稳定时仍可通过包络描述变化。

目标是可编辑的近似音色。24 kHz 采样率下无法保留 12 kHz 以上的内容。随机噪声、混响、密集瞬态和多个交错的扫频可能失真。更大预算提供更多自由度，有限迭代下不保证每个声音都更接近原声。此版本面向短音效，不面向音乐或语音重建。

## 预算与文件内容

| 预算上限 | 正弦分量上限 | 噪声分量上限 | 频率精度 | 常规幅度精度 |
| --- | ---: | ---: | ---: | ---: |
| 256 B | 4 | 2 | 16 位 | 8 位 |
| 1 KB | 8 | 4 | 20 位 | 12 位 |
| 4 KB | 16 | 8 | 24 位 | 16 位 |

上限包含 16 字节文件头。1 KB 按 1024 字节计算。各层可以独立分配控制点，每个瞬态固定 11 字节，每个纹理包络值采用 8 位平方根量化。所有分量和时间点共用一份预算，编码时逐字节检验。JSON 保留可编辑的字段，体积不受二进制预算限制。

## 在 Rust 中单独播放参数

如果只要二进制解码和合成，可以关闭默认的 `json` 特性。此时核心库只依赖 Rust 标准库。

```toml
[dependencies]
tinysfx-core = { path = "../resfx/crates/core", default-features = false }
```

按实际目录调整上面的相对路径。以下代码返回 24 kHz 单声道浮点采样，可以交给调用方的混音器。

```rust
use tinysfx_core::{decode, synthesize};

fn render_sfx(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let patch = decode(bytes)?;
    Ok(synthesize(&patch))
}
```

播放时不需要 WAV、路径、频谱、分析库、窗口或模型。相同构建下相同参数和随机种子可重复合成。不同平台的浮点函数可能存在末位差异。

## 验证与部署

```sh
cargo test --locked --workspace
cargo test --locked -p tinysfx-core --no-default-features
cargo run --release --locked -p resfx-check -- 500
```

最后一条命令会按三档预算测试七个样本，并用独立进程从导出的参数重建 WAV。结果保存在 `target/listen/`，包含 WAV、SFX、JSON 和测量表。网页直接对原始 WAV 求解。

构建好 `target/site` 后，可以在 Python 虚拟环境中运行浏览器验收。脚本默认启动临时本地 HTTP 服务。

```sh
python -m pip install playwright==1.66.1
python -m playwright install chromium webkit
bash scripts/build-player.sh
python tests/players.py
python tests/browser.py --full
python tests/browser.py --game
python tests/browser.py --url https://l-chris.github.io/resfx/
```

默认测试覆盖 JS 和 Rust 输出一致性、MP3 拖拽和选择、中英文、语言回退、独立参数导入、编辑、播放、下载和切换爆炸音效时的页面高度。`--full` 验证 10 秒音效的拟合、独立回放和七段示例的三档预算。`--game` 逐一拟合 125 个游戏样本。构建时由 `scripts/catalog.py` 校验 WAV、生成波形缩略图和时长，页面只在选择对应音效时加载完整音频。

[Web 工作流](.github/workflows/pages.yml) 在 Ubuntu 上运行 Rust 检查、WASM 构建和 Chromium 验收。只有 main 的成功构建会将 `target/site` 发布到 GitHub Pages。仓库 Pages 来源选择 GitHub Actions。无需提交编译产物。

## 项目结构

| 路径 | 职责 |
| --- | --- |
| [crates/core](crates/core) | 参数、确定性合成、SFX 编解码与 JSON |
| [crates/inverse](crates/inverse) | WAV 下混与重采样、STFT、初始估计、损失与优化 |
| [web/resfx.js](web/resfx.js) | 独立纯 JS 播放器，包含 SFX 解码、合成和 Web Audio 播放 |
| [crates/player](crates/player) | 仅解码和合成的 Rust WASM 播放器 |
| [crates/web](crates/web) | Rust 算法的 WebAssembly 接口 |
| [web](web) | 静态页面、浏览器音频、独立的拟合与渲染工作线程 |
| [tests](tests) | 浏览器验收、独立测量与文件往返测试 |

## 许可

代码和原创测试信号采用 [MIT](LICENSE) 许可。两份录音采用 CC0。《大魔法师》音效保留原有权利归属。来源和裁剪区间详见[样本说明](samples/README.md)。

## 鸣谢

- [Linux.do](https://linux.do)
