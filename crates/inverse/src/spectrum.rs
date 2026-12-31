//! 时间平均单边幅度谱（dBFS）。

use crate::dsp::{Stft, frame_count};

/// 2048 点 FFT、Hann 窗、50% 重叠、中心对齐帧，时间平均功率后转 dBFS。
///
/// 返回 1025 个值（含 DC 与 Nyquist）。满幅正弦落在 bin 中心时该 bin ≈ 0 dBFS；
/// 静音返回全 -120 dBFS 下限。空输入返回 1025 个 -120。
pub fn spectrum(samples: &[f32]) -> Vec<f32> {
    const N: usize = 2048;
    const HOP: usize = 1024;
    const FLOOR_DB: f32 = -120.0;
    let bins = N / 2 + 1;
    let mut st = Stft::new(N, HOP);
    let frames = frame_count(samples.len(), HOP);
    let mut power = vec![0.0f64; bins];
    let mut mags = vec![0.0f32; bins];
    for i in 0..frames {
        st.magnitudes(samples, i, &mut mags);
        for k in 0..bins {
            let m = mags[k] as f64;
            power[k] += m * m;
        }
    }
    let inv = 1.0 / frames as f64;
    power
        .iter()
        .map(|&p| {
            let mean = p * inv;
            if mean <= 0.0 {
                FLOOR_DB
            } else {
                (10.0 * mean.log10()).max(FLOOR_DB as f64) as f32
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn length_and_silence() {
        let s = spectrum(&[]);
        assert_eq!(s.len(), 1025);
        assert!(s.iter().all(|&v| v <= -119.0));
        let z = spectrum(&vec![0.0; 48000]);
        assert!(z.iter().all(|&v| v <= -119.0));
    }

    #[test]
    fn full_scale_sine_near_zero_db() {
        let sr = crate::SAMPLE_RATE as f32;
        // 精确 bin 中心：k=85 → 996.09Hz，长信号使平均稳定。
        let k = 85;
        let f = k as f32 * sr / 2048.0;
        let x: Vec<f32> = (0..48000)
            .map(|i| (TAU * f * i as f32 / sr).sin())
            .collect();
        let s = spectrum(&x);
        assert!((s[k] - 0.0).abs() < 0.5, "bin {k} = {}", s[k]);
        // 邻近 bin 明显更低（Hann 主瓣外）。
        assert!(s[k + 3] < -30.0);
    }

    #[test]
    fn dc_signal() {
        let x = vec![0.5f32; 24000];
        let s = spectrum(&x);
        // DC 0.5 → -6 dBFS。
        assert!((s[0] - (-6.0)).abs() < 1.0, "dc {}", s[0]);
        // 远 bin 显著低于 DC 峰（对称 Hann 泄漏约 -45dB）。
        assert!(s[10] < s[0] - 25.0, "bin10 {} vs dc {}", s[10], s[0]);
    }
}
