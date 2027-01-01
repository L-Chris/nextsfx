//! 确定性合成器：时变正弦、白噪声/带通噪声、指数衰减与软限幅。
//!
//! 数值策略：相位累加、滤波与包络计算用 f64，输出落 f32；
//! 噪声用 xorshift32 PRNG（种子派生自 `patch.seed` 与层序号）。
//! 同构建环境下同参数同种子可逐位重复；不承诺跨平台逐位一致。

use std::cell::Cell;

use crate::SAMPLE_RATE;
use crate::patch::{Noise, Patch, Tone, Transient, validate};

const TAU: f64 = std::f64::consts::TAU;

/// 按时间线性插值的曲线求值器。
///
/// 时间点优先使用显式网格，否则纹理噪声等距采样，其他层使用平方时间。
/// 内部缓存当前段索引：渲染时 t 单调递增，只在越过节点时前进，
/// 每采样 O(1)；非单调访问自动回退重定位，保证任意调用顺序正确。
struct Curve<'a> {
    values: &'a [f32],
    times: Vec<f64>,
    seg: Cell<usize>,
}

impl<'a> Curve<'a> {
    fn new(values: &'a [f32], dur: f64, knots: &[u16], linear: bool) -> Self {
        let n = values.len();
        let times = (0..n)
            .map(|i| {
                let u = i as f64 / (n - 1) as f64;
                if !knots.is_empty() {
                    knots[i] as f64 / 65535. * dur
                } else if linear {
                    u * dur
                } else {
                    u * u * dur
                }
            })
            .collect();
        Curve {
            values,
            times,
            seg: Cell::new(0),
        }
    }

    /// 在时间 t（秒）处按时间线性插值；端点外钳位到端点值。
    fn at(&self, t: f64) -> f64 {
        let n = self.values.len();
        let mut seg = self.seg.get();
        if t < self.times[seg] {
            seg = 0;
        }
        while seg + 1 < n && self.times[seg + 1] <= t {
            seg += 1;
        }
        self.seg.set(seg);
        if seg + 1 >= n {
            return self.values[n - 1] as f64;
        }
        let t0 = self.times[seg];
        let t1 = self.times[seg + 1];
        let f = (t - t0) / (t1 - t0);
        let a = self.values[seg] as f64;
        let b = self.values[seg + 1] as f64;
        a + (b - a) * f
    }
}

/// 限幅天花板：小于 1 的最大 f32。tanh 在大输入下会饱和到 1.0，
/// 必须显式钳位才能严格保证 |y| < 1。
const LIMIT_CEIL: f32 = 1.0 - f32::EPSILON / 2.0;

/// 软膝限幅：|x| <= 0.8 线性通过，之上用 tanh 平滑渐近并钳到 LIMIT_CEIL。
/// 保证输出有限且 |y| < 1，膝点 C1 连续，不引入爆音。
fn limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs();
    if a <= 0.8 {
        return x;
    }
    let knee = 0.8 + 0.2 * ((a - 0.8) / 0.2).tanh();
    x.signum() * knee.min(LIMIT_CEIL)
}

/// xorshift32 均匀噪声样本，映射到 [-1, 1)（取高 24 位保证 f32 精度）。
fn white(state: &mut u32) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x >> 8) as f64 / 8_388_608.0 - 1.0
}

/// 由 patch 种子与层序号派生非零 PRNG 状态（splitmix32 终混）。
fn noise_state(seed: u32, index: usize) -> u32 {
    let mut s = seed ^ 0x9E37_79B9u32.wrapping_mul(index as u32 + 1);
    s ^= s >> 16;
    s = s.wrapping_mul(0x85EB_CA6B);
    s ^= s >> 13;
    s = s.wrapping_mul(0xC2B2_AE35);
    s ^= s >> 16;
    if s == 0 {
        s = 0x6D2B_79F5;
    }
    s
}

fn render_tone(tone: &Tone, dur: f64, out: &mut [f32]) {
    let freq = Curve::new(&tone.freq, dur, &tone.times, false);
    let amp = Curve::new(&tone.amp, dur, &tone.times, false);
    let dt = 1.0 / SAMPLE_RATE as f64;
    let mut phase = tone.phase as f64;
    // 指数衰减用 f64 递推乘数：每层一次 exp，逐样本一次乘法。
    // 120000 步累计相对漂移约 1e-11，远低于 f32 输出精度。
    let mut dec = 1.0f64;
    let dec_step = (-(tone.decay as f64) * dt).exp();
    for (k, slot) in out.iter_mut().enumerate() {
        let t = k as f64 * dt;
        let env = amp.at(t) * dec;
        *slot += (env * phase.sin()) as f32;
        // 每步增量 < TAU（f <= 11900 < SR/2），单次回绕即可保持有界。
        phase += TAU * freq.at(t) * dt;
        if phase >= TAU {
            phase -= TAU;
        }
        dec *= dec_step;
    }
}

/// RBJ 双二阶带通（0 dB 峰值增益），f64 系数与状态，Direct Form I。
/// Q = center / bandwidth；参数范围内极点恒在单位圆内，稳定。
struct Bandpass {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Bandpass {
    fn new(center: f32, bandwidth: f32) -> Self {
        let w0 = TAU * center as f64 / SAMPLE_RATE as f64;
        let q = center as f64 / bandwidth as f64;
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Bandpass {
            b0: alpha / a0,
            b1: 0.,
            b2: -alpha / a0,
            a1: -2.0 * w0.cos() / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    // RBJ low/high-pass biquads. Three sections per edge form a sixth-order Butterworth response.
    fn edge(hz: f64, q: f64, high: bool) -> Self {
        let w = TAU * hz / SAMPLE_RATE as f64;
        let alpha = w.sin() / (2. * q);
        let a0 = 1. + alpha;
        let sign = if high { -1. } else { 1. };
        let b0 = (1. - sign * w.cos()) / (2. * a0);
        Self {
            b0,
            b1: 2. * sign * b0,
            b2: b0,
            a1: -2. * w.cos() / a0,
            a2: (1. - alpha) / a0,
            x1: 0.,
            x2: 0.,
            y1: 0.,
            y2: 0.,
        }
    }
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn render_noise(noise: &Noise, seed: u32, index: usize, dur: f64, out: &mut [f32]) {
    let n = out.len();
    let mut state = noise_state(seed, index);
    let mut src = vec![0.0f32; n];
    let mut sum_sq = 0.0f64;
    if noise.center == 0.0 {
        for slot in src.iter_mut() {
            let x = white(&mut state);
            sum_sq += x * x;
            *slot = x as f32;
        }
    } else if noise.texture.as_ref().is_some_and(|t| t.sharp) {
        let low = (noise.center - 0.5 * noise.bandwidth).max(10.) as f64;
        let high = (noise.center + 0.5 * noise.bandwidth).min(11990.) as f64;
        let mut filters: [Bandpass; 6] = std::array::from_fn(|i| {
            let q = 0.5 / ((2 * (i % 3) + 1) as f64 * std::f64::consts::PI / 12.).cos();
            Bandpass::edge(if i < 3 { low } else { high }, q, i < 3)
        });
        // Warm the filter so an already sounding noise bed does not start at zero.
        for k in 0..n + 512 {
            let mut y = white(&mut state);
            for filter in &mut filters {
                y = filter.process(y);
            }
            if k >= 512 {
                src[k - 512] = y as f32;
                sum_sq += y * y;
            }
        }
    } else {
        let mut bp = Bandpass::new(noise.center, noise.bandwidth);
        for slot in src.iter_mut() {
            let y = bp.process(white(&mut state));
            sum_sq += y * y;
            *slot = y as f32;
        }
    }
    // 滤波后（白噪声同样）归一到 RMS ≈ 0.5，再乘幅度包络。
    let rms = (sum_sq / n as f64).sqrt();
    if rms < 1e-12 {
        return;
    }
    let scale = 0.5 / rms;
    let amp = Curve::new(&noise.amp, dur, &noise.times, noise.texture.is_some());
    let dt = 1.0 / SAMPLE_RATE as f64;
    let mut dec = 1.0f64;
    let dec_step = (-(noise.decay as f64) * dt).exp();
    let (rate, depth, phase) = noise.texture.as_ref().map_or((0., 0., 0.), |t| {
        (t.rate as f64, t.depth as f64, t.phase as f64)
    });
    let (sn, cs) = (rate * dt * TAU).sin_cos();
    let (mut m, mut c) = phase.sin_cos();
    for (k, slot) in out.iter_mut().enumerate() {
        let t = k as f64 * dt;
        let env = amp.at(t) * dec;
        *slot += (src[k] as f64 * scale * env * (1. + depth * m)) as f32;
        (m, c) = (m * cs + c * sn, c * cs - m * sn);
        dec *= dec_step;
    }
}

/// A short, independently seeded band-limited burst. Gain denotes twice the peak envelope RMS.
fn render_hit(hit: &Transient, seed: u32, index: usize, out: &mut [f32]) {
    let start = (hit.start * (out.len() - 1) as f32).round() as usize;
    let ms = SAMPLE_RATE as f64 / 1000.;
    let attack = hit.attack_ms as f64 * ms;
    let tau = hit.release_ms as f64 * ms;
    let mut state = noise_state(seed, index + 64);
    let mut bp = Bandpass::new(hit.center.max(20.), hit.bandwidth);
    let mut sample = || {
        let x = white(&mut state);
        if hit.center == 0. { x } else { bp.process(x) }
    };
    let mut sum = 0.;
    for _ in 0..384 {
        sum += sample().powi(2);
    }
    let gain = 0.5 * hit.gain as f64 / (sum / 384.).sqrt().max(1e-10);
    let decay = (-1. / tau).exp();
    let mut tail = 1.;
    for (k, y) in out[start..]
        .iter_mut()
        .take((attack + 9. * tau).ceil() as usize)
        .enumerate()
    {
        let env = if (k as f64) < attack {
            k as f64 / attack
        } else {
            let a = tail;
            tail *= decay;
            a
        };
        *y += (sample() * gain * env) as f32;
    }
}

/// 按 patch 渲染单声道 f32 PCM，长度恰为 `patch.samples`。
///
/// 混合所有正弦与噪声层后经软限幅，输出保证有限且幅度 < 1。
/// 对非法 patch（[`validate`] 不通过）返回空 `Vec`，绝不 panic、
/// 不做超大分配。同构建环境下同参数同种子结果逐位可重复。
pub fn synthesize(patch: &Patch) -> Vec<f32> {
    if validate(patch).is_err() {
        return Vec::new();
    }
    let n = patch.samples as usize;
    let dur = n as f64 / SAMPLE_RATE as f64;
    let mut out = vec![0.0f32; n];
    for tone in &patch.tones {
        render_tone(tone, dur, &mut out);
    }
    for (i, noise) in patch.noises.iter().enumerate() {
        render_noise(noise, patch.seed, i, dur, &mut out);
    }
    for (i, hit) in patch.transients.iter().enumerate() {
        render_hit(hit, patch.seed, i, &mut out);
    }
    for x in out.iter_mut() {
        *x = limit(*x);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_bounds_and_continuity() {
        for x in [
            -1000.0f32,
            -10.0,
            -1.0,
            -0.8,
            -0.3,
            0.0,
            0.3,
            0.8,
            1.0,
            10.0,
            1000.0,
            1e30,
            f32::MAX,
        ] {
            let y = limit(x);
            assert!(y.is_finite() && y.abs() < 1.0, "x={x} y={y}");
            assert!(y.signum() == x.signum() || x == 0.0);
        }
        assert_eq!(limit(f32::NAN), 0.0);
        assert_eq!(limit(f32::INFINITY), 0.0);
        // 膝点附近 C1 连续：数值导数接近 1。
        let h = 1e-4;
        let d = (limit(0.8 + h) - limit(0.8 - h)) / (2.0 * h);
        assert!((d - 1.0).abs() < 1e-3, "derivative {d}");
    }

    #[test]
    fn curve_quadratic_time_linear_interp() {
        // 4 点曲线 [0,1,2,3]，dur=1：点时间 0, 1/9, 4/9, 1。
        let vals = [0.0f32, 1.0, 2.0, 3.0];
        let c = Curve::new(&vals, 1.0, &[], false);
        assert_eq!(c.at(0.0), 0.0);
        assert_eq!(c.at(1.0), 3.0);
        assert_eq!(c.at(2.0), 3.0); // 端点外钳位
        // t = 1/9 与 4/9 恰为节点。
        assert!((c.at(1.0 / 9.0) - 1.0).abs() < 1e-12);
        assert!((c.at(4.0 / 9.0) - 2.0).abs() < 1e-12);
        // 节点之间按时间线性：t = (1/9+4/9)/2 = 5/18 → 1.5。
        assert!((c.at(5.0 / 18.0) - 1.5).abs() < 1e-12);
    }

    #[test]
    fn white_noise_range_and_determinism() {
        let mut s1 = noise_state(123, 0);
        let mut s2 = noise_state(123, 0);
        let mut s3 = noise_state(123, 1);
        let mut differs = false;
        for _ in 0..1000 {
            let a = white(&mut s1);
            assert!((-1.0..1.0).contains(&a));
            assert_eq!(a, white(&mut s2));
            if a != white(&mut s3) {
                differs = true;
            }
        }
        assert!(differs);
        assert_ne!(noise_state(0, 0), 0);
    }

    #[test]
    fn bandpass_stable_extremes() {
        // 极端 Q（高 Q 窄带、低 Q 宽带）下运行 5 秒不发散。
        for (c, bw) in [(11900.0f32, 20.0), (20.0, 12000.0), (1000.0, 20.0)] {
            let mut bp = Bandpass::new(c, bw);
            let mut state = noise_state(7, 0);
            let mut max = 0.0f64;
            for _ in 0..120000 {
                let y = bp.process(white(&mut state));
                assert!(y.is_finite());
                max = max.max(y.abs());
            }
            assert!(max < 10.0, "center={c} bw={bw} max={max}");
        }
    }
}
