# nextsfx

> [!IMPORTANT]
> **本项目由 Qwen 4 开发**

**[在线打开 nextsfx](https://l-chris.github.io/nextsfx/)** · [样本来源](samples/README.md) · [测试报告](docs/REPORT.md) · [SFX1 格式](crates/core/FORMAT.md)

把 0.1 到 5 秒的 WAV 音效拟合成可编辑的振荡器和噪声参数。网页通过 WebAssembly 运行 Rust 算法，音频留在浏览器里。导出的 `.sfx` 只含参数，在另一台设备上也可以独立合成。

## 在浏览器里试听

页面按浏览器偏好顺序选择中文或英文，都不匹配时使用英文。页首显示当前语言。手动切换中文或 English 后，浏览器会记住选择。切换语言保留当前音效、参数和拟合进度。

1. 打开页面后默认运行「激光射击」。可选择「示例」中的七段基准音效、切换到「大魔法师」的 125 段游戏音效，或拖入本地 WAV。支持分组筛选和中英文名称、文件名搜索。手机上可以横向滑动音效列表。
2. 切换 **256 B / 1 KB / 4 KB**，网页会按新预算重新拟合。默认迭代 **500** 轮，也可以选择 **200** 或 **1000** 轮，再点「开始拟合」。点击「停止优化」或按 Esc 可保留已收到的最佳解。
3. 点击「播放原声」和「播放合成」，用 **A/B** 在相同位置切换。点波形跳转，点循环图标反复试听。快捷键 A 和 B 分别控制原声和合成，S 切换，L 循环。
4. 「频谱对比」按对数频率显示平均幅度，「拟合损失」显示每轮最佳值。右侧可以选振荡器或噪声层，修改频率、衰减、相位和噪声参数。切换振幅包络或频率曲线，拖动控制点或输入数值。时间点在起音处更密集。
5. 从右上角导出二进制参数、JSON 或 16 位合成 WAV。重新打开页面，直接导入 `.sfx` 或 JSON 即可独立试听和编辑。导入新文件、切换示例或重新拟合会替换当前结果，请先保存需要的修改。

需要支持 WebAssembly SIMD、模块化 Web Worker 和 Web Audio 的现代浏览器。应用不依赖账号或计算服务器。页面本身和公开测试样本由 GitHub Pages 提供。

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

输入统一下混为 24 kHz 单声道。程序在短时傅里叶变换（STFT）上检测局部峰值，插值细化频率，按预测频率连接跨帧峰值。从轨迹估计幅度与指数衰减，对剩余能量分频带建模。纯噪声也是候选，适合风声等没有稳定音高的输入。

优化器通过整组增益和逐参数坐标搜索改进初解。每轮搜索的候选通过二进制量化后再合成，与原声比较。损失综合多分辨率频谱、对数幅度、响度包络、频带能量和瞬态。权重定义在 [LossWeights](crates/inverse/src/loss.rs)，可调用 `loss_with_weights` 比较不同设置。

目标是可编辑的近似音色。24 kHz 采样率下无法保留 12 kHz 以上的内容。随机噪声、混响、密集瞬态和多个交错的扫频可能失真。更大预算提供更多自由度，有限迭代下不保证每个声音都更接近原声。此版本面向短音效，不面向音乐或语音重建。

## 预算与文件内容

| 预算上限 | 正弦分量上限 | 噪声分量上限 | 每条曲线点数 | 频率精度 | 幅度精度 | 满配大小 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 256 B | 4 | 2 | 15 | 16 位 | 8 位 | 243 B |
| 1 KB | 8 | 4 | 19 | 20 位 | 12 位 | 991 B |
| 4 KB | 16 | 8 | 41 | 24 位 | 16 位 | 4079 B |

上限包含文件头。1 KB 按 1024 字节计算。分量较少时文件随之变小。参数包括档位、时长、种子、正弦频率与幅度曲线、相位、衰减、噪声中心和带宽。控制点在开头更密集，适合短促起音。JSON 保留可编辑的字段，体积不受二进制预算限制。

## 在 Rust 中单独播放参数

如果只要二进制解码和合成，可以关闭默认的 `json` 特性。此时核心库只依赖 Rust 标准库。

```toml
[dependencies]
tinysfx-core = { path = "../nextsfx/crates/core", default-features = false }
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
cargo run --release --locked -p nextsfx-check -- 96
```

最后一条命令会按三档预算测试七个样本，并用独立进程从导出的参数重建 WAV。结果保存在 `target/listen/`，包含 WAV、SFX、JSON 和测量表。网页直接对原始 WAV 求解。

构建好 `target/site` 后，可以在 Python 虚拟环境中运行浏览器验收。脚本默认启动临时本地 HTTP 服务。

```sh
python -m pip install playwright==1.66.1
python -m playwright install chromium
python tests/browser.py --full
python tests/browser.py --game
python tests/browser.py --url https://l-chris.github.io/nextsfx/
```

默认测试覆盖中英文、语言回退、独立参数导入、编辑、播放、下载和切换爆炸音效时的页面高度。`--full` 测试原始七段音效的三档预算。`--game` 逐一拟合 125 个游戏样本。构建时由 `scripts/catalog.py` 校验 WAV、生成波形缩略图和时长，页面只在选择对应音效时加载完整音频。

[Web 工作流](.github/workflows/pages.yml) 在 Ubuntu 上运行 Rust 检查、WASM 构建和 Chromium 验收。只有 main 的成功构建会将 `target/site` 发布到 GitHub Pages。仓库 Pages 来源选择 GitHub Actions。无需提交编译产物。

## 项目结构

| 路径 | 职责 |
| --- | --- |
| [crates/core](crates/core) | 参数、确定性合成、SFX1 编解码与 JSON |
| [crates/inverse](crates/inverse) | WAV 下混与重采样、STFT、初始估计、损失与优化 |
| [crates/web](crates/web) | Rust 算法的 WebAssembly 接口 |
| [web](web) | 静态页面、浏览器音频、独立的拟合与渲染工作线程 |
| [tests](tests) | 浏览器验收、独立测量与文件往返测试 |

## 许可

代码和原创测试信号采用 [MIT](LICENSE) 许可。两份录音采用 CC0。《大魔法师》音效保留原有权利归属。来源和裁剪区间详见[样本说明](samples/README.md)。
