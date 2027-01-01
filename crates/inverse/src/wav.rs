//! WAV 读取：hound 解码、多声道下混、Kaiser 窗 sinc 多相抗混叠重采样到 24 kHz。
//!
//! 支持 8/16/24/32-bit 整数与 32-bit 浮点 PCM，任意声道数；采样率上限 384 kHz。
//! 读取前按源端帧数与采样率用 u64 交叉乘法严格拒绝短于 0.1 秒或长于 10 秒的文件，
//! 避免巨大分配；拒绝非有限（NaN/Inf）样本。

use hound::{SampleFormat, WavReader};
use std::{
    io::{Cursor, Read},
    path::Path,
};
use tinysfx_core::{MAX_SAMPLES, MIN_SAMPLES, SAMPLE_RATE};

/// 允许的最高源采样率（Hz）。
const MAX_SOURCE_RATE: u32 = 384_000;

/// 读取 WAV 并返回单声道、24 kHz 的 f32 样本（约 [-1, 1]）。
///
/// 时长必须落在 `[0.1, 10]` 秒（含端点），否则返回 `Err`。
pub fn load_wav(path: &Path) -> Result<Vec<f32>, String> {
    read_samples(WavReader::open(path).map_err(|e| format!("无法打开 WAV：{e}"))?)
}

/// 浏览器 File 或 fetch 的 WAV 字节与路径导入共用校验、下混及重采样。
pub fn decode_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    read_samples(WavReader::new(Cursor::new(bytes)).map_err(|e| format!("无法解码 WAV：{e}"))?)
}

fn read_samples(mut reader: WavReader<impl Read>) -> Result<Vec<f32>, String> {
    let spec = reader.spec();
    if spec.channels == 0 {
        return Err("WAV 声道数为 0".into());
    }
    if spec.sample_rate == 0 || spec.sample_rate > MAX_SOURCE_RATE {
        return Err(format!(
            "WAV 采样率 {} 超出 (0, {MAX_SOURCE_RATE}]",
            spec.sample_rate
        ));
    }
    if spec.bits_per_sample == 0 || spec.bits_per_sample > 32 {
        return Err(format!("WAV 位深 {} 不支持", spec.bits_per_sample));
    }

    // 读取前严格校验时长：frames/rate ∈ [0.1, 10]，用 u64 交叉乘法避免浮点与溢出。
    let frames = reader.duration() as u64;
    let rate = spec.sample_rate as u64;
    if frames == 0 {
        return Err("WAV 不含任何样本".into());
    }
    let scaled_frames = frames * u64::from(SAMPLE_RATE);
    if scaled_frames < rate * u64::from(MIN_SAMPLES) {
        return Err(format!("WAV 时长短于 0.1 秒（{frames} 帧 @ {rate} Hz）"));
    }
    if scaled_frames > rate * u64::from(MAX_SAMPLES) {
        return Err(format!("WAV 时长超过 10 秒（{frames} 帧 @ {rate} Hz）"));
    }

    let channels = spec.channels as usize;
    let mono = match spec.sample_format {
        SampleFormat::Float => collect_downmix(reader.samples::<f32>(), channels)?,
        SampleFormat::Int => {
            // hound 的 samples::<i32>() 保留原始位深（符号扩展），须按 2^(bits-1) 归一。
            let scale = 1.0f32 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            collect_downmix(
                reader.samples::<i32>().map(|r| r.map(|v| v as f32 * scale)),
                channels,
            )?
        }
    };
    if mono.is_empty() {
        return Err("WAV 不含任何样本".into());
    }
    Ok(resample(&mono, spec.sample_rate, SAMPLE_RATE))
}

/// 按声道帧分组下混（平均），逐样本检查有限性。`iter` 为已归一的交错样本。
fn collect_downmix<I>(iter: I, channels: usize) -> Result<Vec<f32>, String>
where
    I: Iterator<Item = Result<f32, hound::Error>>,
{
    let mut mono: Vec<f32> = Vec::new();
    let mut acc = 0.0f32;
    let mut ch = 0usize;
    for (i, s) in iter.enumerate() {
        let v = s.map_err(|e| format!("WAV 解码失败（样本 {i}）：{e}"))?;
        if !v.is_finite() {
            return Err(format!("WAV 含非有限样本（索引 {i}）"));
        }
        acc += v.clamp(-1.0, 1.0);
        ch += 1;
        if ch == channels {
            mono.push(acc / channels as f32);
            acc = 0.0;
            ch = 0;
        }
    }
    if ch > 0 {
        // 末尾不足一帧：按实际声道数平均。
        mono.push(acc / ch as f32);
    }
    Ok(mono)
}

/// 抗混叠重采样（多相 Kaiser-sinc 插值）。确定性，f64 定位。
pub fn resample(input: &[f32], in_rate: u32, out_rate: u32) -> Vec<f32> {
    if input.is_empty() || in_rate == 0 || out_rate == 0 {
        return Vec::new();
    }
    if in_rate == out_rate {
        return input.to_vec();
    }
    let out_len =
        ((input.len() as u64 * out_rate as u64 + (in_rate as u64 / 2)) / in_rate as u64) as usize;
    if out_len == 0 {
        return Vec::new();
    }

    // 截止频率取 min(in,out) 的 45%，留出过渡带。
    let cutoff = 0.45 * in_rate.min(out_rate) as f64;
    let fc = cutoff / in_rate as f64; // 归一化到输入采样率
    // 过渡带宽度（归一化到输入率）：下采样到输出 Nyquist；上采样到输入 Nyquist（≈0.05）。
    let stop = if out_rate < in_rate {
        out_rate as f64 / 2.0
    } else {
        in_rate as f64 / 2.0
    };
    let df = ((stop - cutoff) / in_rate as f64).max(0.002);
    // Kaiser A≈60dB：N ≈ 3.6 / Δf。
    let n_taps = (((3.6 / df).ceil() as usize) | 1).clamp(15, 2047);
    let half = (n_taps / 2) as i64;
    let beta = 5.65;
    let i0_beta = bessel_i0(beta);

    const PHASES: usize = 256;
    let mut table = vec![vec![0.0f32; n_taps]; PHASES];
    for (p, row) in table.iter_mut().enumerate() {
        let frac = p as f64 / PHASES as f64;
        let mut sum = 0.0f64;
        for (j, tap) in row.iter_mut().enumerate() {
            let k = j as i64 - half;
            let u = k as f64 - frac;
            let x = u / half as f64;
            let win = if x.abs() <= 1.0 {
                bessel_i0(beta * (1.0 - x * x).max(0.0).sqrt()) / i0_beta
            } else {
                0.0
            };
            let h = 2.0 * fc * sinc(2.0 * fc * u) * win;
            *tap = h as f32;
            sum += h;
        }
        // 每相位归一化直流增益为 1。
        if sum.abs() > 1e-9 {
            for tap in row.iter_mut() {
                *tap = (*tap as f64 / sum) as f32;
            }
        }
    }

    let ratio = in_rate as f64 / out_rate as f64;
    let mut out = Vec::with_capacity(out_len);
    for n in 0..out_len {
        let x = n as f64 * ratio;
        let mut i0 = x.floor() as i64;
        let frac = x - i0 as f64;
        let mut p = (frac * PHASES as f64).round() as usize;
        if p == PHASES {
            p = 0;
            i0 += 1;
        }
        let row = &table[p];
        let mut acc = 0.0f32;
        for (j, tap) in row.iter().enumerate() {
            let idx = i0 + j as i64 - half;
            if idx >= 0 && (idx as usize) < input.len() {
                acc += tap * input[idx as usize];
            }
        }
        out.push(acc);
    }
    out
}

#[inline]
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// 第一类修正贝塞尔函数 I0（级数）。
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    let half_x = x / 2.0;
    for k in 1..64 {
        term *= (half_x / k as f64) * (half_x / k as f64);
        sum += term;
        if term < sum * 1e-14 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sine(rate: u32, secs: f32, freq: f32, amp: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .map(|i| amp * (TAU * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    #[test]
    fn resample_identity() {
        let x = sine(24000, 0.1, 1000.0, 0.8);
        let y = resample(&x, 24000, 24000);
        assert_eq!(x, y);
    }

    #[test]
    fn downsample_preserves_tone_and_length() {
        for rate in [44100u32, 48000, 96000] {
            let x = sine(rate, 0.5, 1000.0, 0.9);
            let y = resample(&x, rate, 24000);
            assert!((y.len() as i64 - 12000).abs() <= 2);
            let spec = crate::spectrum(&y);
            let bin = (1000.0f32 * 2048.0 / 24000.0).round() as usize;
            let peak = spec[bin - 1..=bin + 1]
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            let db = 20.0 * 0.9f32.log10();
            assert!(
                (peak - db).abs() < 1.5,
                "rate {rate} peak {peak} expect {db}"
            );
        }
    }

    #[test]
    fn downsample_antialias() {
        // 15kHz 高于输出 Nyquist(12k)，若不抗混叠会折叠到 9kHz。
        let x = sine(48000, 0.5, 15000.0, 0.9);
        let y = resample(&x, 48000, 24000);
        let spec = crate::spectrum(&y);
        let alias_bin = (9000.0f32 * 2048.0 / 24000.0).round() as usize;
        let alias = spec[alias_bin - 2..=alias_bin + 2]
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(alias < -40.0, "alias level {alias} dB");
    }

    #[test]
    fn upsample_no_images() {
        // 16kHz 输入 6kHz 信号，上采样到 24kHz；镜像在 16k-6k=10kHz（< 12k Nyquist，可索引）。
        let x = sine(16000, 0.3, 6000.0, 0.9);
        let y = resample(&x, 16000, 24000);
        assert!((y.len() as i64 - 7200).abs() <= 2);
        let spec = crate::spectrum(&y);
        let bin = (6000.0f32 * 2048.0 / 24000.0).round() as usize;
        assert!(spec[bin] > -3.0);
        let img = (10000.0f32 * 2048.0 / 24000.0).round() as usize;
        assert!(spec[img] < -50.0, "image {}", spec[img]);
    }

    #[test]
    fn resample_empty() {
        assert!(resample(&[], 48000, 24000).is_empty());
    }
}
