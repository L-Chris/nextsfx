# 开发与测试

[resfx](../README.zh-CN.md) · [English](DEVELOPMENT.md) · [播放接入](PLAYBACK.zh-CN.md)

## 本地构建

在仓库根目录执行。需要稳定版 Rust（2024 edition）、Bash 和 Python 3。wasm-bindgen CLI 版本应与 [Cargo.lock](../Cargo.lock) 一致。

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
bash scripts/build-web.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/site
```

打开[本地编辑器](http://127.0.0.1:8000/)。[构建脚本](../scripts/build-web.sh)会重新生成 `target/site`，其中包含 WASM 模块和[样本目录](../scripts/catalog.py)。修改代码后重新构建并刷新。请通过 HTTP 访问，以便加载工作线程和音频文件。

## 拟合原理

1. [网页编辑器](../web)在 Worker 中运行 [Rust WASM 接口](../crates/web)。[逆向分析库](../crates/inverse)处理 24 kHz 单声道采样。
2. [频谱分析](../crates/inverse/src/analysis.rs)用短窗跟踪快速扫频，用[长窗](../crates/inverse/src/texture.rs)寻找稳定音调。[音高跟踪](../crates/inverse/src/pitch.rs)处理滑音、颤音和共享基频的谐波。求解器会比较多种正弦、滤波噪声和短促瞬态的组合。
3. [预算分配](../crates/inverse/src/allocate.rs)估计每多用一个字节能减少多少误差。曲线转折处保留更多控制点，平稳段减少开销。[核心库](../crates/core)编码参数，再按量化后的实际数值合成。
4. [优化器](../crates/inverse/src/fit.rs)逐项或成组调整参数，保留历史误差最低的结果。[损失权重](../crates/inverse/src/loss.rs)涵盖多分辨率频谱、对数幅度、包络、频带能量、瞬态、调制、频谱形状、整体电平、频率偏移和纹理。更大的预算提供更多选择，有限轮次下未必更接近原声。

SFX 预算包含 16 字节文件头和所有分量，不存储波形、频谱或文件路径。字段布局和量化精度见[二进制规格](../crates/core/FORMAT.md)。[JavaScript 播放器](../web/resfx.js)与 [Rust WASM 播放器](../crates/player)读取相同的文件。

## 验证改动

```sh
cargo test --locked --workspace
cargo test --locked -p tinysfx-core --no-default-features
cargo run --release --locked -p resfx-check -- 500
```

最后一条命令会对 7 段样本分别测试三档预算，再由独立进程从参数重建 WAV。`target/listen/` 下会生成 WAV、SFX、JSON 和测量表。

浏览器验收需要先构建编辑器。以下命令在 Python 虚拟环境内执行，[测试脚本](../tests)会自行启动本地 HTTP 服务。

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

默认测试覆盖播放、导入、编辑、导出、语言选择和布局。`--full` 增测 10 秒音效和 7 段示例的三档预算。`--game` 逐一拟合 125 段大魔法师音效。最后两条命令单独构建播放器并测量性能。

## 测量结果

- [拟合报告](REPORT.md) · [42 段对照数据](matching.csv) · [原生 Rust 数据](results.csv)。跨版本比较需用同一套损失函数复评。
- [播放性能报告](PLAYERS.md) · [逐段合成耗时](players.csv) · [首次加载耗时](startup.csv)。播放和逆向拟合分开计时。
