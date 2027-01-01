//! tinysfx-core：轻量、确定性的音效合成器与紧凑 `.sfx` 参数格式。
//!
//! 纯 Rust 实现，不依赖音频/分析/GUI 库。所有合成均按固定采样率
//! [`SAMPLE_RATE`] 进行。确定性承诺：同一构建环境下，相同参数与种子
//! 的合成结果可逐位重复；因使用标准库 `sin`/`exp` 等超越函数，
//! 不承诺跨平台/跨工具链逐位一致。
//!
//! 公共 API：
//! - [`synthesize`]：按参数渲染 PCM（f32，单声道）。
//! - [`encode`] / [`decode`]：紧凑小端 `.sfx` 二进制格式（见 `FORMAT.md`）。
//! - `to_json` / `from_json`：人类可读的 JSON 表示
//!   （需默认开启的 `json` feature；关闭后 crate 无任何三方依赖）。
//! - [`validate`]：严格参数校验。
//!
//! 非法输入不会 panic：[`encode`] / `to_json` 返回 `Err`，
//! [`synthesize`] 对非法 patch 返回空 `Vec`（避免超大分配与非有限音频）。

#![forbid(unsafe_code)]

mod budget;
mod format;
mod patch;
mod synth;

pub use budget::Budget;
pub use format::{decode, encode, encoded_len};
pub use patch::{Noise, Patch, Texture, Tone, Transient, validate};
pub use synth::synthesize;

#[cfg(feature = "json")]
pub use patch::{from_json, to_json};

/// 固定采样率（Hz）。
pub const SAMPLE_RATE: u32 = 24000;

/// 最短时长 0.1 秒对应的采样数。
pub const MIN_SAMPLES: u32 = SAMPLE_RATE / 10;

/// 最长时长 10 秒对应的采样数。
pub const MAX_SAMPLES: u32 = SAMPLE_RATE * 10;
