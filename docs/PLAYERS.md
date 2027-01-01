# SFX 浏览器播放性能

[单文件 JS 播放器](../web/resfx.js) · [Rust 播放器](../crates/player) · [各音效数据](players.csv) · [首次运行记录](startup.csv)

游戏只需合成与播放已有的 .sfx 时，可以直接使用纯 JS 版本。它包含校验、解码、全部合成模块和 Web Audio 接口，无需 WASM 或原始音频。编辑器的逆向拟合继续用 Rust + WASM。

以下测量对应 [9020c03](https://github.com/L-Chris/resfx/tree/9020c03) 的 17 个样例。当前测试脚本会读取更新后的全部 34 个样例。播放代码未变，但合成参数和样例数量会影响计时。

## 预热后的合成时间

在 Apple M6、macOS 27.0 的同一台机器上，用 Playwright 分别启动无头 Chromium 161.0.8219.4 和 WebKit 27.2。17 个示例均使用 SFX 1 KB 档的参数，合计 47.03 秒单声道音频。表格为毫秒，越低越快。

| 浏览器 | 17 段 JS | 17 段 Rust WASM | JS 耗时变化 | JS 每段均值 | Rust 每段均值 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Chromium | 51.74 | 49.40 | +4.7% | 3.04 | 2.91 |
| WebKit | 43.37 | 45.91 | -5.5% | 2.55 | 2.70 |

| 音效 | Chromium JS | Chromium Rust | WebKit JS | WebKit Rust |
| --- | ---: | ---: | ---: | ---: |
| [蓄力](https://l-chris.github.io/resfx/compare.html#archmage/charge) | 4.55 | 4.42 | 3.75 | 4.00 |
| [电流](https://l-chris.github.io/resfx/compare.html#archmage/current) | 5.15 | 5.12 | 3.88 | 4.50 |
| 按钮 | 0.20 | 0.19 | 0.18 | 0.20 |
| 激光 | 0.69 | 0.74 | 0.53 | 0.69 |
| 风声 | 1.68 | 1.38 | 1.78 | 1.47 |

两个引擎在同一 Web Worker 内接收同一份 Uint8Array，返回独立的 24 kHz Float32Array。计时包含参数校验、解码、合成、输出分配和 WASM 边界拷贝。排除页面绘图、网络、Worker 通信、音频设备和逆向分析。短音效每批自动重复到约 12 ms 或 128 次，使用两者相同的重复次数。每段交替先后顺序测 20 轮，取每轮单次均摊时间的中位数。17 段合计为这些中位数之和。

各段计时取决于音色、滤波器、浏览器即时编译和设备负载。此处的小差距不保证在其他设备复现，尤其不能直接推算手机耗时。实际游戏可以复用已生成的 AudioBuffer。上述时间只在首次合成或参数变更时产生。

## 首次使用

本地 HTTP 服务，提前读取蓄力参数，每次新建浏览器上下文，交替测量两个模块各 10 次。各列分别取中位数。总时间从动态导入开始，到获得第一段 4 秒 PCM 为止，包含模块加载、初始化和首次合成。浏览器进程、操作系统及编译缓存可能复用，网络耗时不代表公网。

| 浏览器 | JS 加载 | Rust 加载 | JS 首次合成 | Rust 首次合成 | JS 总计 | Rust 总计 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Chromium | 1.10 | 2.30 | 8.85 | 9.10 | 9.90 | 11.40 |
| WebKit | 1.00 | 3.00 | 13.00 | 10.00 | 14.00 | 13.00 |

## 播放器体积与一致性

本地构建产物按文件分别用 gzip -9 或 Brotli 11 压缩，单位为字节。线上实际传输大小随服务器压缩设置和编译工具链变化。

| 运行时 | 原始 | gzip | Brotli |
| --- | ---: | ---: | ---: |
| resfx.js | 10,489 | 3,913 | 3,399 |
| rust-player.js + rust-player_bg.wasm | 88,883 | 34,229 | 29,750 |

JS 文件含 MIT 许可和 Web Audio 辅助函数。Rust 列包含 WASM 及 wasm-bindgen 绑定，构建使用独立的 player 配置，开启 LTO，沿用 release 的速度优化。两者都不需要编辑器、FFT 或拟合器。

17 份基准参数在两个浏览器上的 JS 和 Rust 输出逐采样相同。另用 [24 项一致性用例](../tests/playback.js) 对照 JS 播放器和 Rust 编辑器，覆盖三种预算、普通/陡峭滤波器、非均匀曲线、调制、瞬态、白噪声和限幅，最大绝对差约 5.96 × 10⁻⁸。测试也检查了重复合成、截断文件、非法标志和 Web Audio 输出。不同平台的浮点差异仍可能产生末位偏差。

## 复现

按[开发与测试](DEVELOPMENT.zh-CN.md)准备 Web 工具链和 Python Playwright。运行以下命令会在本机启动临时 HTTP 服务，并将实测 CSV 写到 target/players。

```sh
bash scripts/build-web.sh
bash scripts/build-player.sh
python -m playwright install chromium webkit
python tests/players.py
python tests/browser.py --browser chromium
python tests/browser.py --browser webkit
```
