//! 纯工具函数：重采样、曲线重采样、参数钳制/量化、文件识别与格式化。
//! 全部为纯函数，便于单元测试；不依赖 UI / 音频设备。

use std::path::Path;

use tinysfx_core::{Budget, Noise, Patch, SAMPLE_RATE, Tone};

/// 最短/最长时长（秒），与 core 的 MIN_SAMPLES / MAX_SAMPLES 对齐。
pub const MIN_SECS: f32 = 0.1;
pub const MAX_SECS: f32 = 5.0;
pub const MIN_SAMPLES: u32 = 2400;
pub const MAX_SAMPLES: u32 = 120_000;

pub const FREQ_MIN: f32 = 20.0;
pub const FREQ_MAX: f32 = 11900.0;
pub const BW_MIN: f32 = 20.0;
pub const BW_MAX: f32 = 12000.0;
pub const DECAY_MAX: f32 = 100.0;

/// 线性插值重采样（24 kHz ↔ 设备采样率）。
///
/// 输出长度向上取整，保证不短于按比例应有的长度；末端样本保持。
pub fn resample_linear(src: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if src.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return src.to_vec();
    }
    let out_len = ((src.len() as f64) * (to_rate as f64) / (from_rate as f64)).ceil() as usize;
    if src.len() == 1 {
        return vec![src[0]; out_len];
    }
    let step = from_rate as f64 / to_rate as f64;
    let last = src.len() - 1;
    (0..out_len)
        .map(|i| {
            let t = i as f64 * step;
            let i0 = (t.floor() as usize).min(last);
            if i0 >= last {
                src[last]
            } else {
                let f = (t - i0 as f64) as f32;
                src[i0] * (1.0 - f) + src[i0 + 1] * f
            }
        })
        .collect()
}

/// 把一条固定点曲线重采样到新的点数。
///
/// core 在**真实时间**上线性插值：旧节点 `i` 位于时间 `(i/(n-1))^2`。
/// 新节点 `j` 的弯曲坐标 `u = j/(m-1)`，真实时间 `t = u^2`；落在旧节点
/// `i0, i1`（归一化索引）之间时权重为 `(t^2 - i0^2) / (i1^2 - i0^2)`。
pub fn resample_curve(old: &[f32], new_len: usize) -> Vec<f32> {
    if new_len == 0 {
        return Vec::new();
    }
    if old.is_empty() {
        return vec![0.0; new_len];
    }
    if old.len() == 1 || new_len == 1 {
        return vec![old[0]; new_len];
    }
    let n = old.len();
    let denom = (n - 1) as f64;
    (0..new_len)
        .map(|j| {
            let u = j as f64 / (new_len - 1) as f64;
            let t2 = u * u;
            // 旧节点 k 的时间为 (k/(n-1))^2，单调 ⇒ 用 u*(n-1) 定位区间。
            let x = u * denom;
            let i0 = (x.floor() as usize).min(n - 2); // 末节点归入最后一段
            let i1 = i0 + 1;
            let a = (i0 as f64 / denom).powi(2);
            let b = (i1 as f64 / denom).powi(2);
            let w = if b > a {
                ((t2 - a) / (b - a)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let w = w as f32;
            old[i0] * (1.0 - w) + old[i1] * w
        })
        .collect()
}

fn clamp_finite(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_finite() { x.clamp(lo, hi) } else { lo }
}

/// 按规格把 patch 钳制到合法范围，并把曲线点数/层数对齐到预算。
pub fn clamp_patch(p: &Patch, budget: Budget) -> Patch {
    let (max_tones, max_noises, pts) = budget.limits();
    let mut out = p.clone();
    out.budget = budget;
    out.samples = out.samples.clamp(MIN_SAMPLES, MAX_SAMPLES);
    out.tones.truncate(max_tones);
    out.noises.truncate(max_noises);
    for t in &mut out.tones {
        t.freq = resample_curve(&t.freq, pts)
            .into_iter()
            .map(|v| clamp_finite(v, FREQ_MIN, FREQ_MAX))
            .collect();
        t.amp = resample_curve(&t.amp, pts)
            .into_iter()
            .map(|v| clamp_finite(v, 0.0, 1.0))
            .collect();
        t.decay = clamp_finite(t.decay, 0.0, DECAY_MAX);
        t.phase = clamp_finite(t.phase, 0.0, std::f32::consts::TAU);
    }
    for n in &mut out.noises {
        n.center = if n.center == 0.0 {
            0.0
        } else {
            clamp_finite(n.center, FREQ_MIN, FREQ_MAX)
        };
        n.bandwidth = clamp_finite(n.bandwidth, BW_MIN, BW_MAX);
        n.amp = resample_curve(&n.amp, pts)
            .into_iter()
            .map(|v| clamp_finite(v, 0.0, 1.0))
            .collect();
        n.decay = clamp_finite(n.decay, 0.0, DECAY_MAX);
    }
    out
}

/// 经过 encode→decode 的量化解；音频试听与导出都使用它，保证一致。
/// 编解码失败时退回钳制解（正常情况下不会发生）。
pub fn quantize_patch(p: &Patch) -> Patch {
    let clamped = clamp_patch(p, p.budget);
    match tinysfx_core::encode(&clamped)
        .ok()
        .and_then(|bytes| tinysfx_core::decode(&bytes).ok())
    {
        Some(q) => clamp_patch(&q, q.budget),
        None => clamped,
    }
}

/// 切换预算档：clamp_patch 会按新档点数重采样曲线并截断超额的层。
pub fn change_budget(p: &Patch, budget: Budget) -> Patch {
    clamp_patch(p, budget)
}

/// 参数文件（.sfx / JSON）读入上限，避免误读巨大文件。
pub const MAX_PARAM_FILE_BYTES: u64 = 1 << 20; // 1 MiB

/// 带大小上限的参数文件读取（先查元数据，再限量读取）。
pub fn read_param_file(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|e| format!("无法读取文件信息：{e}"))?;
    if meta.len() > MAX_PARAM_FILE_BYTES {
        return Err(format!(
            "参数文件过大（{}），上限 {}",
            human_bytes(meta.len()),
            human_bytes(MAX_PARAM_FILE_BYTES)
        ));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_PARAM_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取文件失败：{e}"))?;
    if bytes.len() as u64 > MAX_PARAM_FILE_BYTES {
        return Err("参数文件过大".into());
    }
    Ok(bytes)
}

/// 一个默认的可听 patch（0.5 s 的 440 Hz 短音）。
pub fn default_patch() -> Patch {
    let budget = Budget::K1;
    let pts = budget.limits().2;
    quantize_patch(&Patch {
        budget,
        seed: 1,
        samples: SAMPLE_RATE / 2,
        tones: vec![Tone {
            freq: vec![440.0; pts],
            amp: vec![0.8; pts],
            decay: 14.0,
            phase: 0.0,
        }],
        noises: vec![],
    })
}

pub fn new_tone(budget: Budget) -> Tone {
    let pts = budget.limits().2;
    Tone {
        freq: vec![440.0; pts],
        amp: vec![0.8; pts],
        decay: 12.0,
        phase: 0.0,
    }
}

pub fn new_noise(budget: Budget) -> Noise {
    let pts = budget.limits().2;
    Noise {
        center: 0.0,
        bandwidth: 1000.0,
        amp: vec![0.5; pts],
        decay: 20.0,
    }
}

/// 文件类型（按扩展名优先，其次内容嗅探）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Wav,
    Sfx,
    Json,
}

pub fn classify_file(path: &Path, head: &[u8]) -> FileKind {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("wav") => return FileKind::Wav,
        Some("sfx") => return FileKind::Sfx,
        Some("json") => return FileKind::Json,
        _ => {}
    }
    if head.starts_with(b"RIFF") {
        FileKind::Wav
    } else if head.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        FileKind::Json
    } else {
        FileKind::Sfx
    }
}

/// 人类可读字节数。
pub fn human_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let n = n as f64;
    if n >= MB {
        format!("{:.2} MB", n / MB)
    } else if n >= KB {
        format!("{:.1} KB", n / KB)
    } else {
        format!("{} B", n as u64)
    }
}

pub fn fmt_secs(secs: f32) -> String {
    if secs >= 1.0 {
        format!("{:.2} s", secs)
    } else {
        format!("{:.0} ms", secs * 1000.0)
    }
}

pub fn fmt_loss(loss: f32) -> String {
    if !loss.is_finite() {
        return "—".into();
    }
    if loss != 0.0 && loss.abs() < 0.001 {
        format!("{:.2e}", loss)
    } else {
        format!("{:.4}", loss)
    }
}

/// 压缩倍数（WAV 字节 / sfx 字节）。
pub fn compression_ratio(wav_bytes: u64, sfx_bytes: usize) -> Option<f32> {
    if sfx_bytes == 0 {
        return None;
    }
    Some(wav_bytes as f32 / sfx_bytes as f32)
}

/// 把 seek 时间钳制到当前源时长内。
pub fn clamp_seek(secs: f32, duration: f32) -> f32 {
    if !secs.is_finite() {
        0.0
    } else {
        secs.clamp(0.0, duration.max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, secs: f32, rate: u32) -> Vec<f32> {
        let n = (secs * rate as f32) as usize;
        (0..n)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    #[test]
    fn resample_empty_and_same_rate() {
        assert!(resample_linear(&[], 24000, 48000).is_empty());
        let v = vec![0.1, 0.2, 0.3];
        assert_eq!(resample_linear(&v, 24000, 24000), v);
    }

    #[test]
    fn resample_dc_preserved() {
        let src = vec![0.5f32; 240];
        for to in [8000u32, 22050, 44100, 48000, 96000] {
            let out = resample_linear(&src, 24000, to);
            let expect_len = (240.0 * to as f64 / 24000.0).ceil() as usize;
            assert_eq!(out.len(), expect_len);
            for s in &out {
                assert!((s - 0.5).abs() < 1e-6, "rate {to}");
            }
        }
    }

    #[test]
    fn resample_single_sample() {
        let out = resample_linear(&[0.7], 24000, 48000);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|&s| s == 0.7));
    }

    #[test]
    fn resample_preserves_sine_frequency() {
        // 440 Hz @24k → 48k：时长不变 ⇒ 过零次数不变（±2），样本数翻倍。
        let src = sine(440.0, 0.5, 24000);
        let out = resample_linear(&src, 24000, 48000);
        let crossings = |v: &[f32]| {
            v.windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count()
        };
        let c0 = crossings(&src);
        let c1 = crossings(&out);
        assert!((c1 as i64 - c0 as i64).abs() <= 2, "{c0} vs {c1}");
        assert_eq!(out.len(), src.len() * 2);
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn resample_ramp_endpoints() {
        let src: Vec<f32> = (0..=100).map(|i| i as f32 / 100.0).collect();
        let out = resample_linear(&src, 24000, 48000);
        assert!((out[0] - 0.0).abs() < 1e-6);
        assert!((out[out.len() - 1] - 1.0).abs() < 1e-3);
        // 单调不减
        assert!(out.windows(2).all(|w| w[1] >= w[0] - 1e-6));
    }

    #[test]
    fn curve_resample_constant_and_endpoints() {
        let old = vec![0.3f32; 15];
        let out = resample_curve(&old, 41);
        assert!(out.iter().all(|&v| (v - 0.3).abs() < 1e-6));
        // 评审给定的基准：[0,1] 重采样 3 点 ⇒ 中间点位于真实时间 0.25。
        let mid = resample_curve(&[0.0, 1.0], 3);
        assert_eq!(mid.len(), 3);
        assert!((mid[0] - 0.0).abs() < 1e-6);
        assert!((mid[1] - 0.25).abs() < 1e-6, "got {}", mid[1]);
        assert!((mid[2] - 1.0).abs() < 1e-6);
        // 时间线性曲线 v(t)=t：节点值 (i/(n-1))^2 重采样后仍精确。
        let n = 15;
        let time_linear: Vec<f32> = (0..n)
            .map(|i| (i as f32 / (n - 1) as f32).powi(2))
            .collect();
        let m = 41;
        let out = resample_curve(&time_linear, m);
        for (j, &value) in out.iter().enumerate() {
            let expect = (j as f32 / (m - 1) as f32).powi(2);
            assert!((value - expect).abs() < 1e-4, "j={j}");
        }
    }

    #[test]
    fn curve_resample_degenerate() {
        assert!(resample_curve(&[], 5).iter().all(|&v| v == 0.0));
        assert_eq!(resample_curve(&[0.9], 4), vec![0.9; 4]);
        assert_eq!(resample_curve(&[0.2, 0.8], 1), vec![0.2]);
        assert!(resample_curve(&[0.2, 0.8], 0).is_empty());
    }

    #[test]
    fn curve_resample_roundtrip_shape() {
        // 15 → 41 → 15 应近似还原（端点精确）。
        let old: Vec<f32> = (0..15)
            .map(|i| (i as f32 * 0.7).sin() * 0.5 + 0.5)
            .collect();
        let back = resample_curve(&resample_curve(&old, 41), 15);
        for (a, b) in old.iter().zip(&back) {
            assert!((a - b).abs() < 0.05, "{a} vs {b}");
        }
    }

    fn sample_patch(budget: Budget) -> Patch {
        let pts = budget.limits().2;
        Patch {
            budget,
            seed: 7,
            samples: 12000,
            tones: vec![Tone {
                freq: vec![440.0; pts],
                amp: vec![0.9; pts],
                decay: 10.0,
                phase: 0.0,
            }],
            noises: vec![Noise {
                center: 0.0,
                bandwidth: 800.0,
                amp: vec![0.4; pts],
                decay: 5.0,
            }],
        }
    }

    #[test]
    fn clamp_fixes_out_of_range() {
        let mut p = sample_patch(Budget::K1);
        p.tones[0].freq[0] = 5.0;
        p.tones[0].freq[1] = 99000.0;
        p.tones[0].amp[0] = -1.0;
        p.tones[0].amp[1] = 4.0;
        p.tones[0].decay = 500.0;
        p.tones[0].phase = -2.0;
        p.noises[0].center = 3.0;
        p.noises[0].bandwidth = 99999.0;
        p.samples = 10;
        let c = clamp_patch(&p, Budget::K1);
        assert_eq!(c.tones[0].freq[0], FREQ_MIN);
        assert_eq!(c.tones[0].freq[1], FREQ_MAX);
        assert_eq!(c.tones[0].amp[0], 0.0);
        assert_eq!(c.tones[0].amp[1], 1.0);
        assert_eq!(c.tones[0].decay, DECAY_MAX);
        assert_eq!(c.tones[0].phase, 0.0);
        assert_eq!(c.noises[0].center, FREQ_MIN);
        assert_eq!(c.noises[0].bandwidth, BW_MAX);
        assert_eq!(c.samples, MIN_SAMPLES);
    }

    #[test]
    fn clamp_truncates_layers_and_fixes_curve_len() {
        let mut p = sample_patch(Budget::K4);
        let (mt, mn, pts) = Budget::B256.limits();
        p.tones = vec![p.tones[0].clone(); mt + 3];
        p.noises = vec![p.noises[0].clone(); mn + 2];
        p.tones[0].freq.pop();
        let c = clamp_patch(&p, Budget::B256);
        assert_eq!(c.tones.len(), mt);
        assert_eq!(c.noises.len(), mn);
        assert!(
            c.tones
                .iter()
                .all(|t| t.freq.len() == pts && t.amp.len() == pts)
        );
        assert!(c.noises.iter().all(|n| n.amp.len() == pts));
    }

    #[test]
    fn budget_change_keeps_shape_and_limits() {
        let p = sample_patch(Budget::B256);
        let up = change_budget(&p, Budget::K4);
        assert_eq!(up.budget, Budget::K4);
        let pts = Budget::K4.limits().2;
        assert_eq!(up.tones[0].freq.len(), pts);
        // 常数曲线形状不变
        assert!(up.tones[0].freq.iter().all(|&f| (f - 440.0).abs() < 1e-3));
        let down = change_budget(&up, Budget::B256);
        assert_eq!(down.tones[0].freq.len(), Budget::B256.limits().2);
    }

    #[test]
    fn quantize_is_idempotent_and_in_range() {
        let p = quantize_patch(&sample_patch(Budget::K1));
        let again = quantize_patch(&p);
        assert_eq!(p, again, "decode→encode 量化必须幂等");
        assert!(tinysfx_core::encode(&p).is_ok());
        let bytes = tinysfx_core::encode(&p).unwrap();
        assert!(bytes.len() <= Budget::K1.bytes());
    }

    #[test]
    fn classify_by_extension_and_content() {
        assert_eq!(classify_file(Path::new("a.wav"), b""), FileKind::Wav);
        assert_eq!(classify_file(Path::new("a.SFX"), b""), FileKind::Sfx);
        assert_eq!(classify_file(Path::new("a.json"), b""), FileKind::Json);
        assert_eq!(classify_file(Path::new("x"), b"RIFFxxxx"), FileKind::Wav);
        assert_eq!(
            classify_file(Path::new("x"), b"  {\"a\":1}"),
            FileKind::Json
        );
        assert_eq!(classify_file(Path::new("x"), b"\x01\x02bin"), FileKind::Sfx);
    }

    #[test]
    fn formatting() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5.00 MB");
        assert_eq!(fmt_secs(0.05), "50 ms");
        assert_eq!(fmt_secs(1.25), "1.25 s");
        assert_eq!(fmt_loss(f32::NAN), "—");
        assert_eq!(compression_ratio(1000, 0), None);
        assert!((compression_ratio(1000, 100).unwrap() - 10.0).abs() < 1e-6);
        assert_eq!(clamp_seek(-1.0, 0.5), 0.0);
        assert_eq!(clamp_seek(9.0, 0.5), 0.5);
    }

    #[test]
    fn default_patch_valid() {
        let p = default_patch();
        assert!(tinysfx_core::encode(&p).is_ok());
        let pcm = tinysfx_core::synthesize(&p);
        assert_eq!(pcm.len(), p.samples as usize);
        assert!(pcm.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn param_file_size_limit() {
        let dir = std::env::temp_dir().join(format!("nextsfx-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("small.sfx");
        std::fs::write(&small, [1u8, 2, 3]).unwrap();
        assert_eq!(read_param_file(&small).unwrap(), vec![1, 2, 3]);
        let big = dir.join("big.json");
        std::fs::write(&big, vec![b' '; (MAX_PARAM_FILE_BYTES + 1) as usize]).unwrap();
        let err = read_param_file(&big).unwrap_err();
        assert!(err.contains("过大"), "{err}");
        let missing = dir.join("missing.sfx");
        assert!(read_param_file(&missing).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
