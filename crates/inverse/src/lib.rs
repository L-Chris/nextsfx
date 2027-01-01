//! 音效逆向合成：从真实录音拟合成 `tinysfx_core::Patch`。
//!
//! 公开 API（顶层导出）：
//! - [`load_wav`]：读取 WAV（hound），下混 + 抗混叠重采样到 [`SAMPLE_RATE`]。
//! - [`spectrum`]：2048 点 FFT 时间平均单边 dBFS（含 DC 与 Nyquist，共 1025 值）。
//! - [`loss`] / [`loss_with_weights`]：多分辨率 STFT + 对数谱 + 包络 + 频带 + 瞬态 + 调制统一损失。
//! - [`fit`]：分析初解 + 量化 + 坐标搜索优化，进度回调始终给出历史最佳且已 encode/decode 量化的 patch。
//!
//! 设计要点：参考特征与 FFT 计划只计算一次并缓存；全流程确定性（无并行、无随机，
//! 噪声实现由 `patch.seed` 决定）；取消通过 `AtomicBool::load(Relaxed)` 在每次评估前检查。

mod allocate;
mod analysis;
mod balance;
mod dsp;
mod fit;
mod loss;
mod perceptual;
mod pitch;
mod spectrum;
mod texture;
mod wav;

pub use fit::{Progress, fit};
pub use loss::{LossWeights, loss, loss_with_weights};
pub use spectrum::spectrum;
pub use wav::{decode_wav, load_wav};

// 便捷再导出核心类型，便于上层只依赖本 crate。
pub use tinysfx_core::{Budget, Noise, Patch, SAMPLE_RATE, Texture, Tone, Transient};
