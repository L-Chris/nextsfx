# nextsfx

> [!IMPORTANT]
> **本项目由 Qwen 4 开发**

将 0.1 到 5 秒的 WAV 音效拟合成一组可以编辑的振荡器和噪声参数。保存的 `.sfx` 在没有原始录音的机器上也能独立合成。适合比较游戏音效的存储成本与音色保真度。

## 快速开始

从源码运行需要支持 Rust 2024 的稳定版 Rust。Windows 推荐使用 x64 MSVC 工具链，安装 Visual Studio Build Tools 的 C++ 桌面开发组件和 Windows SDK。macOS 需要 Xcode 命令行工具。Ubuntu 需要 C 编译工具以及 ALSA、X11、Wayland 和 OpenGL 开发库。

```sh
cargo run --locked --release -p tinysfx-app
```

macOS 可在项目根目录运行 `bash scripts/package-macos.sh`，生成包含样本的 `dist/nextsfx.app`。这是本机签名的测试构建，未公证。

在 Windows x64 上完整解压后打开 `nextsfx.exe`，保留旁边的 `samples` 目录即可访问七个样本。也可以给程序传入一个 WAV、二进制参数或 JSON 路径。

1. 将 WAV 拖入窗口，或点 **Import file…**。可从 **Test samples** 里的 `button.wav` 或 `laser.wav` 开始。
2. 在左侧选预算和迭代次数，点 **Analyze**。按 **Esc** 或点分析区的 **Stop** 提前结束，保留当前最佳解。曲线记录该次分析的最佳损失。
3. 用 **A** 听原声，**B** 听合成声。**A/B** 切换时保留播放位置，**L** 切换循环，空格暂停或继续，**S** 停止。点击波形可以定位。
4. 分析完成后，在右侧选择正弦或噪声分量，拖动曲线点，调整衰减、相位或种子。合成试听与文件使用同一份量化参数。切换到更小预算会截断超出上限的分量并重采样曲线，比较不同预算时请分别重新分析。
5. 点 **Save .sfx** 保存独立二进制，或用 **Save JSON** 导出文本。重启后直接打开参数即可播放和编辑。没有输出设备时仍可分析和导出。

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

## 测试与试听

```sh
cargo test --locked --workspace
cargo run --locked --release -p nextsfx-check -- 96
```

第二条命令对[七种样本](samples/README.md)各跑三档预算，并用新的子进程读取导出的参数重建 WAV。打开 `target/listen/index.html` 可以离线试听，旁边有每组的 WAV、二进制参数、JSON 和 `results.csv`。详细数据与局限见[测试报告](docs/REPORT.md)。

## 项目结构

| 包 | 职责 |
| --- | --- |
| [tinysfx-core](crates/core) | 声音参数、确定性合成、[二进制格式](crates/core/FORMAT.md)与 JSON |
| [tinysfx-inverse](crates/inverse) | WAV 读入、时频分析、初始估计和迭代优化 |
| [tinysfx-app](crates/app) | egui / eframe 桌面界面和 cpal 设备播放 |
| [nextsfx-check](tests) | 独立测量、文件往返校验和试听页生成 |

## 许可

代码和原创测试信号采用 [MIT](LICENSE) 许可。两份录音采用 CC0，来源和裁剪区间详见[样本说明](samples/README.md)。
