//! 统一感知损失：多分辨率 STFT（线性 + 对数幅度）+ 包络 + 频带能量 + 瞬态 flux + 分频带调制。
//!
//! 参考特征与 FFT 计划在 [`LossContext`] 中只计算一次；候选评估复用引擎与 scratch，
//! 避免每轮重复规划 / 重复计算参考。全流程确定性。

use crate::dsp::{MAG_EPS, Stft, frame_count};

/// 三个 STFT 分辨率（窗长），hop = 窗长 / 4。
pub const RESOLUTIONS: [usize; 3] = [2048, 512, 128];
/// 频带数（20..12000 Hz 对数均分）。
const NBANDS: usize = 16;
/// 包络窗 / hop。
const ENV_WIN: usize = 256;
const ENV_HOP: usize = 128;
const ENV_EPS: f32 = 1e-4;
const BAND_EPS: f32 = 1e-8;
const FLUX_SCALE: f32 = 30.0;

/// 各损失项权重（可调）。默认值使各项量级大致可比。
#[derive(Clone, Copy, Debug)]
pub struct LossWeights {
    /// 三个分辨率 STFT 项权重。
    pub stft: [f32; 3],
    /// 包络项权重。
    pub envelope: f32,
    /// 频带能量项权重。
    pub bands: f32,
    /// 瞬态 flux 项权重。
    pub transient: f32,
    /// Changes in compressed, perceptually spaced band energy over 11 and 43 ms.
    pub modulation: f32,
    /// Long-term log-band error and RMS mismatch, both in dB.
    pub shape: f32,
    pub level: f32,
    /// Per-frame displacement in log frequency (octaves).
    pub transport: f32,
    /// Envelope sparsity and correlation across time and frequency.
    pub texture: f32,
}

impl Default for LossWeights {
    fn default() -> Self {
        Self {
            stft: [1.0, 1.0, 1.0],
            envelope: 1.0,
            bands: 0.75,
            transient: 0.5,
            modulation: 0.22,
            shape: 0.026,
            level: 0.03,
            transport: 0.24,
            texture: 0.16,
        }
    }
}

/// 缓存的参考特征 + FFT 引擎。构造一次，反复评估候选。
pub struct LossContext {
    perception: crate::perceptual::Reference,
    ref_len: usize,
    engines: [Stft; 3],
    ref_frames: [usize; 3],
    ref_mags: [Vec<f32>; 3],
    ref_log: [Vec<f32>; 3],
    ref_sq: [f64; 3],
    band_map: Vec<usize>,
    ref_bands_log: Vec<f32>,
    ref_env_log: Vec<f32>,
    ref_flux_log: Vec<f32>,
    weights: LossWeights,
    // 候选评估 scratch。
    mags: Vec<f32>,
    prev: Vec<f32>,
    band_acc: Vec<f32>,
}

impl LossContext {
    /// 以参考音频与权重构造上下文（预计算全部参考特征）。
    pub fn new(reference: &[f32], weights: LossWeights) -> Self {
        let mut engines = [
            Stft::new(RESOLUTIONS[0], RESOLUTIONS[0] / 4),
            Stft::new(RESOLUTIONS[1], RESOLUTIONS[1] / 4),
            Stft::new(RESOLUTIONS[2], RESOLUTIONS[2] / 4),
        ];
        let ref_frames = [
            frame_count(reference.len(), engines[0].hop),
            frame_count(reference.len(), engines[1].hop),
            frame_count(reference.len(), engines[2].hop),
        ];
        let mut ref_mags = [Vec::new(), Vec::new(), Vec::new()];
        let mut ref_log = [Vec::new(), Vec::new(), Vec::new()];
        let mut ref_sq = [0.0f64; 3];
        let mut mags = vec![0.0f32; engines[0].bins];
        for r in 0..3 {
            let bins = engines[r].bins;
            mags.resize(bins, 0.0);
            let frames = ref_frames[r];
            ref_mags[r] = vec![0.0; frames * bins];
            ref_log[r] = vec![0.0; frames * bins];
            for i in 0..frames {
                engines[r].magnitudes(reference, i, &mut mags);
                let off = i * bins;
                for k in 0..bins {
                    let m = mags[k];
                    ref_mags[r][off + k] = m;
                    ref_log[r][off + k] = (m + MAG_EPS).ln();
                    ref_sq[r] += (m as f64) * (m as f64);
                }
            }
        }

        // 频带映射（基于分辨率 1）。
        let bins1 = engines[1].bins;
        let sr = crate::SAMPLE_RATE as f32;
        let mut edges = [0.0f32; NBANDS + 1];
        for (j, e) in edges.iter_mut().enumerate() {
            *e = 20.0 * (12000.0f32 / 20.0).powf(j as f32 / NBANDS as f32);
        }
        let mut band_map = vec![0usize; bins1];
        for (k, bm) in band_map.iter_mut().enumerate() {
            let f = k as f32 * sr / RESOLUTIONS[1] as f32;
            let mut b = 0;
            while b < NBANDS - 1 && f >= edges[b + 1] {
                b += 1;
            }
            *bm = b;
        }
        // 参考频带能量（ln）。
        let mut ref_bands_log = vec![0.0; ref_frames[1] * NBANDS];
        let mut band_acc = [0.0f32; NBANDS];
        for i in 0..ref_frames[1] {
            band_acc.fill(0.0);
            let off = i * bins1;
            for k in 0..bins1 {
                let m = ref_mags[1][off + k];
                band_acc[band_map[k]] += m * m;
            }
            for b in 0..NBANDS {
                ref_bands_log[i * NBANDS + b] = (band_acc[b] + BAND_EPS).ln();
            }
        }

        // 参考包络（ln RMS）。
        let env_frames = frame_count(reference.len(), ENV_HOP);
        let ref_env_log: Vec<f32> = (0..env_frames)
            .map(|i| (env_rms(reference, i) + ENV_EPS).ln())
            .collect();

        // 参考瞬态 flux（ln(1+scale*flux)），基于分辨率 2。
        let bins2 = engines[2].bins;
        let mut ref_flux_log = vec![0.0; ref_frames[2]];
        let mut prev = vec![0.0f32; bins2];
        for (i, lf) in ref_flux_log.iter_mut().enumerate() {
            let off = i * bins2;
            let mut flux = 0.0f32;
            for k in 0..bins2 {
                let d = ref_mags[2][off + k] - prev[k];
                if d > 0.0 {
                    flux += d;
                }
                prev[k] = ref_mags[2][off + k];
            }
            *lf = (1.0 + FLUX_SCALE * flux).ln();
        }

        let max_bins = engines[0].bins;
        Self {
            perception: crate::perceptual::Reference::new(reference, &ref_mags[0], &ref_mags[2]),
            ref_len: reference.len(),
            engines,
            ref_frames,
            ref_mags,
            ref_log,
            ref_sq,
            band_map,
            ref_bands_log,
            ref_env_log,
            ref_flux_log,
            weights,
            mags: vec![0.0; max_bins],
            prev: vec![0.0; max_bins],
            band_acc: vec![0.0; NBANDS],
        }
    }

    /// 评估候选音频相对参考的损失（≥0，相同信号 → 0）。长度不同按零填充对齐。
    pub fn evaluate(&mut self, candidate: &[f32]) -> f32 {
        let len = self.ref_len.max(candidate.len());
        let w = self.weights;
        let mut total = 0.0f32;
        // For a log band ratio r = candidate - reference, r(t)-r(t-lag)
        // compares the envelope changes without penalizing constant gain twice.
        let mut previous = [[0f32; NBANDS]; 9];
        let mut modulation = 0f64;
        let mut measure = crate::perceptual::Measure::default();

        for r in 0..3 {
            let bins = self.engines[r].bins;
            let hop = self.engines[r].hop;
            let frames = frame_count(len, hop);
            let ref_frames = self.ref_frames[r];
            self.mags.resize(bins, 0.0);
            let mut lin = 0.0f64;
            let mut log = 0.0f64;
            let mut sq_err = 0.0f64;
            let mut band_log = 0.0f64;
            let mut flux_log = 0.0f64;
            if r == 2 {
                self.prev.resize(bins, 0.0);
                self.prev.fill(0.0);
            }
            for i in 0..frames {
                self.engines[r].magnitudes(candidate, i, &mut self.mags);
                if r == 0 {
                    measure.long(&self.perception, i, &self.mags);
                }
                if r == 2 && i % 3 == 0 {
                    measure.short(&self.mags);
                }
                let has_ref = i < ref_frames;
                let off = i * bins;
                if r == 1 {
                    self.band_acc.fill(0.0);
                }
                let mut flux = 0.0f32;
                for k in 0..bins {
                    let mc = self.mags[k];
                    let (mr, lr) = if has_ref {
                        (self.ref_mags[r][off + k], self.ref_log[r][off + k])
                    } else {
                        (0.0, MAG_EPS.ln())
                    };
                    lin += (mc - mr).abs() as f64;
                    log += ((mc + MAG_EPS).ln() - lr).abs() as f64;
                    let d = (mc - mr) as f64;
                    sq_err += d * d;
                    if r == 1 {
                        self.band_acc[self.band_map[k]] += mc * mc;
                    }
                    if r == 2 {
                        let d = mc - self.prev[k];
                        if d > 0.0 {
                            flux += d;
                        }
                        self.prev[k] = mc;
                    }
                }
                if r == 1 {
                    for (b, energy) in self.band_acc.iter().enumerate() {
                        let lb = if has_ref {
                            self.ref_bands_log[i * NBANDS + b]
                        } else {
                            BAND_EPS.ln()
                        };
                        let lc = (energy + BAND_EPS).ln();
                        band_log += (lc - lb).abs() as f64;
                        // Soft audibility floor for modulation prevents fitting the noise floor.
                        let ratio = lc.max(-12.) - lb.max(-12.);
                        for lag in [2, 8] {
                            if i >= lag {
                                modulation +=
                                    (ratio - previous[(i - lag) % 9][b]).abs().min(5.) as f64;
                            }
                        }
                        previous[i % 9][b] = ratio;
                    }
                }
                if r == 2 {
                    let lf = if has_ref { self.ref_flux_log[i] } else { 0.0 };
                    flux_log += ((1.0 + FLUX_SCALE * flux).ln() - lf).abs() as f64;
                }
            }
            let n = (frames * bins) as f64;
            // 谱收敛（SC）：相对谱误差，抑制以宽带噪声替代 tonal 成分。
            let sc = (sq_err / (self.ref_sq[r] + 1e-8 * n)).sqrt();
            let term = (4.0 * lin / n + 0.25 * log / n + 0.50 * sc) as f32;
            total += w.stft[r] * term;
            if r == 1 {
                total += w.modulation * (modulation / (2 * frames * NBANDS) as f64) as f32;
                total += w.bands * (0.25 * band_log / (frames * NBANDS) as f64) as f32;
            }
            if r == 2 {
                total += w.transient * (0.5 * flux_log / frames as f64) as f32;
            }
        }

        // 包络项。
        let env_frames = frame_count(len, ENV_HOP);
        let mut env_log = 0.0f64;
        for i in 0..env_frames {
            let le = if i < self.ref_env_log.len() {
                self.ref_env_log[i]
            } else {
                ENV_EPS.ln()
            };
            env_log += ((env_rms(candidate, i) + ENV_EPS).ln() - le).abs() as f64;
        }
        total += w.envelope * (0.25 * env_log / env_frames as f64) as f32;
        total + measure.score(&self.perception, candidate, &w)
    }
}

/// 中心对齐 RMS 包络帧。
#[inline]
fn env_rms(samples: &[f32], i: usize) -> f32 {
    let center = (i * ENV_HOP) as i64;
    let half = (ENV_WIN / 2) as i64;
    let mut sum = 0.0f64;
    let mut cnt = 0usize;
    for k in 0..ENV_WIN {
        let idx = center + k as i64 - half;
        if idx >= 0 && (idx as usize) < samples.len() {
            let v = samples[idx as usize] as f64;
            sum += v * v;
        }
        cnt += 1;
    }
    (sum / cnt as f64).sqrt() as f32
}

/// 默认权重统一损失。空参考 + 空候选 → 0。
pub fn loss(reference: &[f32], candidate: &[f32]) -> f32 {
    loss_with_weights(reference, candidate, &LossWeights::default())
}

/// 自定义权重统一损失。
pub fn loss_with_weights(reference: &[f32], candidate: &[f32], weights: &LossWeights) -> f32 {
    if reference.is_empty() && candidate.is_empty() {
        return 0.0;
    }
    let mut ctx = LossContext::new(reference, *weights);
    ctx.evaluate(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn tone(freq: f32, n: usize, amp: f32) -> Vec<f32> {
        let sr = crate::SAMPLE_RATE as f32;
        (0..n)
            .map(|i| amp * (TAU * freq * i as f32 / sr).sin())
            .collect()
    }

    #[test]
    fn identical_zero() {
        let x = tone(880.0, 12000, 0.7);
        assert!(loss(&x, &x) < 1e-5);
    }

    #[test]
    fn empty_cases() {
        assert_eq!(loss(&[], &[]), 0.0);
        let x = tone(880.0, 6000, 0.7);
        assert!(loss(&[], &x) > 0.5);
        assert!(loss(&x, &[]) > 0.5);
    }

    #[test]
    fn amplitude_and_noise_increase() {
        let x = tone(880.0, 12000, 0.7);
        let half: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
        assert!(loss(&x, &half) > 0.05);
        // 加噪增大损失。
        let mut noisy = x.clone();
        let mut s = 12345u32;
        for v in noisy.iter_mut() {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            *v += (s as f32 / u32::MAX as f32 - 0.5) * 0.2;
        }
        assert!(loss(&x, &noisy) > loss(&x, &half) * 0.2);
    }

    #[test]
    fn wrong_pitch_penalized() {
        let x = tone(880.0, 12000, 0.7);
        let y = tone(1320.0, 12000, 0.7);
        assert!(loss(&x, &y) > 0.5);
    }

    #[test]
    fn truncation_penalized() {
        let x = tone(880.0, 12000, 0.7);
        let short = x[..6000].to_vec();
        assert!(loss(&x, &short) > 0.1);
    }

    #[test]
    fn weights_change_result() {
        let x = tone(880.0, 12000, 0.7);
        let y = tone(1320.0, 12000, 0.7);
        let a = loss(&x, &y);
        let w = LossWeights {
            stft: [0.0, 0.0, 0.0],
            envelope: 0.0,
            bands: 0.0,
            transient: 1.0,
            modulation: 0.,
            shape: 0.,
            level: 0.,
            transport: 0.,
            texture: 0.,
        };
        let b = loss_with_weights(&x, &y, &w);
        assert!((a - b).abs() > 1e-3);
    }

    #[test]
    fn spectral_convergence_relative_error() {
        let x = tone(880.0, 12000, 0.7);
        let near: Vec<f32> = x.iter().map(|v| v * 0.9).collect();
        let far: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
        let w = LossWeights {
            stft: [1.0, 1.0, 1.0],
            envelope: 0.0,
            bands: 0.0,
            transient: 0.0,
            modulation: 0.,
            shape: 0.,
            level: 0.,
            transport: 0.,
            texture: 0.,
        };
        let ln = loss_with_weights(&x, &near, &w);
        let lf = loss_with_weights(&x, &far, &w);
        assert!(lf > ln, "SC should grow with relative error: {ln} vs {lf}");
        // 静音候选：每分辨率 SC≈0.5 → 三项合计 ≥0.75。
        let lz = loss_with_weights(&x, &vec![0.0; x.len()], &w);
        assert!(lz > 0.7, "silence loss {lz}");
        assert!(loss_with_weights(&x, &x, &w) < 1e-5);
    }
}
