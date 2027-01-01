//! 共享 DSP 基础设施：Hann 窗、缓存的 FFT 计划 / scratch、STFT 帧网格与幅度归一化。
//!
//! 幅度归一化约定：单边幅度 `M_k = c_k * |X_k| / (N * coherent_gain)`，
//! 其中 `c_0 = c_{N/2} = 1`，其余 `c_k = 2`。满幅正弦（amp=1）落在 bin 中心时读数 ≈ 1（0 dBFS）。

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::f32::consts::TAU;
use std::sync::Arc;

/// 对数幅度下限，避免 log(0)。约 -100 dBFS。
pub const MAG_EPS: f32 = 1e-5;

/// Hann 窗（对称），长度 n。
pub fn hann(n: usize) -> Vec<f32> {
    if n <= 1 {
        return vec![1.0; n.max(1)];
    }
    (0..n)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / (n - 1) as f32).cos())
        .collect()
}

/// 固定 hop 网格的帧数：帧 i 中心位于 `i*hop`（前导半窗零填充，起音不被窗端点衰减）。
/// 网格位置与信号长度无关（仅帧数随长度增长），保证参考 / 候选长度不同时帧对齐一致。
pub fn frame_count(len: usize, hop: usize) -> usize {
    if len == 0 { 1 } else { len.div_ceil(hop) }
}

/// 单个分辨率的 STFT 引擎，持有 FFT 计划与 scratch，避免重复规划。
pub struct Stft {
    pub n: usize,
    pub hop: usize,
    pub bins: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// 单边幅度归一化系数（含窗相干增益补偿）。
    norm: Vec<f32>,
}

impl Stft {
    pub fn new(n: usize, hop: usize) -> Self {
        Self::padded(n, hop, 1)
    }

    // Zero padding samples the same window on a finer frequency grid.
    pub fn padded(n: usize, hop: usize, factor: usize) -> Self {
        assert!(n >= 2 && n.is_multiple_of(2) && hop >= 1 && factor >= 1);
        let fft_size = n * factor;
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(fft_size);
        let scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        let window = hann(n);
        let cg = window.iter().sum::<f32>() / n as f32; // Hann ≈ 0.5
        let bins = fft_size / 2 + 1;
        let mut norm = vec![2.0 / (n as f32 * cg); bins];
        norm[0] = 1.0 / (n as f32 * cg);
        norm[bins - 1] = 1.0 / (n as f32 * cg);
        Self {
            n,
            hop,
            bins,
            fft,
            window,
            buf: vec![Complex::new(0.0, 0.0); fft_size],
            scratch,
            norm,
        }
    }

    /// 取第 i 帧（中心 = i*hop），加窗；前导 /  trailing 半窗零填充（中心对齐）。
    #[inline]
    fn gather(&mut self, samples: &[f32], i: usize) {
        self.buf[self.n..].fill(Complex::default());
        let center = (i * self.hop) as i64;
        let half = (self.n / 2) as i64;
        for k in 0..self.n {
            let idx = center + k as i64 - half;
            let s = if idx >= 0 && (idx as usize) < samples.len() {
                samples[idx as usize]
            } else {
                0.0
            };
            self.buf[k] = Complex::new(s * self.window[k], 0.0);
        }
    }

    /// 计算第 i 帧单边幅度到 `mags`（长度 bins）。
    pub fn magnitudes(&mut self, samples: &[f32], i: usize, mags: &mut [f32]) {
        self.gather(samples, i);
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);
        for (k, m) in mags.iter_mut().enumerate() {
            let c = self.buf[k];
            *m = self.norm[k] * (c.re * c.re + c.im * c.im).sqrt();
        }
    }

    /// 同时输出幅度与相位（弧度，rustfft 前向 e^{-j2πkn/N} 约定）。
    pub fn magnitudes_phase(
        &mut self,
        samples: &[f32],
        i: usize,
        mags: &mut [f32],
        phases: &mut [f32],
    ) {
        self.gather(samples, i);
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);
        for (k, m) in mags.iter_mut().enumerate() {
            let c = self.buf[k];
            *m = self.norm[k] * (c.re * c.re + c.im * c.im).sqrt();
            phases[k] = c.im.atan2(c.re);
        }
    }

    /// 帧中心时间（秒）= i*hop / SR（中心对齐）。
    #[inline]
    pub fn center_time(&self, i: usize) -> f32 {
        (i * self.hop) as f32 / crate::SAMPLE_RATE as f32
    }
}

/// 在按时间排序的 (times, vals) 上插值；区间外保持端点值。`log_x` 用于频率（对数域插值，利于扫频）。
pub fn interp(times: &[f32], vals: &[f32], t: f32, log_y: bool) -> f32 {
    debug_assert_eq!(times.len(), vals.len());
    if times.is_empty() {
        return 0.0;
    }
    if t <= times[0] {
        return vals[0];
    }
    let last = times.len() - 1;
    if t >= times[last] {
        return vals[last];
    }
    // 二分查找区间。
    let mut lo = 0usize;
    let mut hi = last;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if times[mid] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let span = times[hi] - times[lo];
    let w = if span > 1e-12 {
        (t - times[lo]) / span
    } else {
        0.0
    };
    if log_y {
        let a = vals[lo].max(1e-6).ln();
        let b = vals[hi].max(1e-6).ln();
        (a + (b - a) * w).exp()
    } else {
        vals[lo] + (vals[hi] - vals[lo]) * w
    }
}

/// 最小二乘拟合 ln(y) 相对 t 的斜率（仅用 y > thresh 的点）。返回 (slope, 点数)。
pub fn log_slope(times: &[f32], vals: &[f32], thresh: f32) -> (f32, usize) {
    let mut n = 0usize;
    let mut st = 0.0f64;
    let mut sy = 0.0f64;
    for (t, v) in times.iter().zip(vals) {
        if *v > thresh && *v > 1e-7 {
            st += *t as f64;
            sy += (*v as f64).ln();
            n += 1;
        }
    }
    if n < 2 {
        return (0.0, n);
    }
    let mt = st / n as f64;
    let my = sy / n as f64;
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for (t, v) in times.iter().zip(vals) {
        if *v > thresh && *v > 1e-7 {
            let dt = *t as f64 - mt;
            num += dt * ((*v as f64).ln() - my);
            den += dt * dt;
        }
    }
    if den < 1e-12 {
        return (0.0, n);
    }
    ((num / den) as f32, n)
}

#[inline]
pub fn wrap_phase(p: f32) -> f32 {
    let tau = TAU;
    let mut x = p % tau;
    if x < 0.0 {
        x += tau;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hann_endpoints_and_gain() {
        let n = 8;
        let w = hann(n);
        assert!(w[0].abs() < 1e-6 && w[n - 1].abs() < 1e-6);
        // 对称 Hann 的均值精确为 0.5*(n-1)/n（n=8 → 7/16）。
        let cg = w.iter().sum::<f32>() / n as f32;
        let expect = 0.5 * (n - 1) as f32 / n as f32;
        assert!((cg - expect).abs() < 1e-6, "cg {cg} expect {expect}");
    }

    #[test]
    fn interp_edges_and_log() {
        let t = [0.0, 1.0, 2.0];
        let v = [100.0, 200.0, 400.0];
        assert!((interp(&t, &v, -1.0, true) - 100.0).abs() < 1e-3);
        assert!((interp(&t, &v, 3.0, true) - 400.0).abs() < 1e-3);
        // 对数域中点应为几何平均。
        let mid = interp(&t, &v, 0.5, true);
        assert!((mid - (100.0f32 * 200.0).sqrt()).abs() < 1.0);
    }

    #[test]
    fn log_slope_recovers_decay() {
        let t: Vec<f32> = (0..50).map(|i| i as f32 * 0.01).collect();
        let v: Vec<f32> = t.iter().map(|x| (-7.0 * x).exp()).collect();
        let (s, n) = log_slope(&t, &v, 1e-4);
        assert_eq!(n, 50);
        assert!((s + 7.0).abs() < 0.05, "slope {s}");
    }

    #[test]
    fn stft_sine_unity() {
        let n = 1024;
        let hop = n / 4;
        let mut st = Stft::new(n, hop);
        let sr = crate::SAMPLE_RATE as f32;
        // 精确 bin 中心频率。
        let k0 = 64;
        let f = k0 as f32 * sr / n as f32;
        let x: Vec<f32> = (0..n).map(|i| (TAU * f * i as f32 / sr).sin()).collect();
        let mut m = vec![0.0; st.bins];
        // 中心对齐：取中心 = n/2 的帧（i=2），整窗落在信号内 → 满幅读数 ≈ 1。
        st.magnitudes(&x, (n / 2) / hop, &mut m);
        assert!((m[k0] - 1.0).abs() < 0.02, "peak {}", m[k0]);
        // 首帧中心在 t=0，前导半窗为零 → 起音幅度约减半（而非被衰减到 0）。
        st.magnitudes(&x, 0, &mut m);
        assert!(m[k0] > 0.4 && m[k0] < 0.6, "attack frame {}", m[k0]);
    }
}
