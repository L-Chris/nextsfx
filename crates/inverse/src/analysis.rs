//! 初解生成（幅度域，相位无关噪声估计）：
//! - 短窗 STFT（512 / hop 96）峰值抛物线插值 + 跨帧音高跟踪（速度预测，适配快扫频）。
//! - 幅度按「峰区能量积分」补偿扫频在长窗内的能量低估。
//! - 噪声估计用**幅度谱 masking**：屏蔽已追踪峰附近能量（含扫频展宽）后取正差，
//!   绝不使用时域残差（避免把相位误差当噪声）。
//! - 初相考虑中心窗 (-1)^k（k·π）与分数 bin 修正，取内部最强帧反推。

use crate::dsp::{Stft, frame_count, interp, log_slope, wrap_phase};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, Ordering};
use tinysfx_core::{Budget, Noise, Patch, SAMPLE_RATE, Tone};

const TR_N: usize = 512;
const TR_HOP: usize = 96;
const SR: f32 = SAMPLE_RATE as f32;
const FREQ_MIN: f32 = 20.0;
const FREQ_MAX: f32 = 11900.0;
/// Hann 主瓣能量因子（稳态正弦峰区 ΣM² ≈ 1.5·amp²）。
const LOBE_ENERGY: f32 = 1.5;

/// 曲线节点时间 `(i/(n-1))^2 * dur`。
pub fn warped_times(npts: usize, dur: f32) -> Vec<f32> {
    (0..npts)
        .map(|i| {
            let u = i as f32 / (npts - 1) as f32;
            u * u * dur
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Peak {
    freq: f32,
    bin: usize,
    amp: f32,
    phase: f32,
}

fn pick_peaks(mags: &[f32], phases: &[f32], n: usize) -> Vec<Peak> {
    let bins = mags.len();
    let mut max_amp = 0.0f32;
    for &m in mags.iter().take(bins - 1).skip(1) {
        if m > max_amp {
            max_amp = m;
        }
    }
    let mut sorted: Vec<f32> = mags[1..bins - 1].to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = sorted[sorted.len() / 2];
    let gate = (max_amp * 0.02).max(median * 4.0).max(1e-4);
    let eps = 1e-7;
    let mut peaks = Vec::new();
    for k in 1..bins - 1 {
        let b0 = mags[k];
        if b0 < gate || b0 <= mags[k - 1] || b0 < mags[k + 1] {
            continue;
        }
        let a = (mags[k - 1] + eps).ln();
        let b = (b0 + eps).ln();
        let c = (mags[k + 1] + eps).ln();
        let den = a - 2.0 * b + c;
        let delta = if den.abs() > 1e-9 {
            (0.5 * (a - c) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let freq = ((k as f32 + delta) * SR / n as f32).clamp(FREQ_MIN, FREQ_MAX);
        let amp = (b - 0.25 * (a - c) * delta).exp();
        peaks.push(Peak {
            freq,
            bin: k,
            amp,
            phase: phases[k],
        });
    }
    peaks
}

#[derive(Clone)]
struct Track {
    frames: Vec<usize>,
    times: Vec<f32>,
    freqs: Vec<f32>,
    bins: Vec<usize>,
    phases: Vec<f32>,
    raw_amps: Vec<f32>,
    amps: Vec<f32>,
    vels: Vec<f32>,
    vel: f32,
    age: usize,
    energy: f32,
}

impl Track {
    fn new(fi: usize, t: f32, p: &Peak) -> Self {
        Self {
            frames: vec![fi],
            times: vec![t],
            freqs: vec![p.freq],
            bins: vec![p.bin],
            phases: vec![p.phase],
            raw_amps: vec![p.amp],
            amps: vec![p.amp],
            vels: vec![0.0],
            vel: 0.0,
            age: 0,
            energy: p.amp * p.amp,
        }
    }
}

/// 峰区能量积分幅度（补偿扫频展宽）。`vel` 为 d(ln f)/dt。
fn region_amp(mags_row: &[f32], bin: usize, freq: f32, vel: f32, n: usize) -> f32 {
    let bins = mags_row.len();
    let spread_hz = vel.abs() * freq * (n as f32 / SR);
    let spread_bins = spread_hz / (SR / n as f32);
    let w = (spread_bins * 0.5).ceil().max(2.0) as usize + 2;
    let lo = bin.saturating_sub(w);
    let hi = (bin + w).min(bins - 1);
    let mut sq = 0.0f32;
    for &m in &mags_row[lo..=hi] {
        sq += m * m;
    }
    (sq / LOBE_ENERGY).sqrt().clamp(0.0, 1.0)
}

/// 跨帧跟踪 + 幅度精化。返回按能量降序轨迹。
fn track_peaks(samples: &[f32], cancel: &AtomicBool) -> (Vec<Track>, Vec<f32>, usize) {
    let mut st = Stft::new(TR_N, TR_HOP);
    let frames = frame_count(samples.len(), TR_HOP);
    let bins = st.bins;
    let dt = TR_HOP as f32 / SR;
    let mut frame_mags = vec![0.0f32; frames * bins];
    let mut mags = vec![0.0f32; bins];
    let mut phases = vec![0.0f32; bins];
    let mut all_peaks: Vec<Vec<Peak>> = Vec::with_capacity(frames);

    for i in 0..frames {
        if cancel.load(Ordering::Relaxed) {
            all_peaks.push(Vec::new());
            continue;
        }
        st.magnitudes_phase(samples, i, &mut mags, &mut phases);
        frame_mags[i * bins..(i + 1) * bins].copy_from_slice(&mags);
        all_peaks.push(pick_peaks(&mags, &phases, TR_N));
    }

    let mut active: Vec<Track> = Vec::new();
    let mut done: Vec<Track> = Vec::new();
    for (i, peaks) in all_peaks.iter().enumerate() {
        let t = st.center_time(i);
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (ti, tr) in active.iter().enumerate() {
            let pred_ln = tr.freqs.last().unwrap().ln() + tr.vel * dt;
            let gate = 0.12 + 1.5 * tr.vel.abs() * dt;
            for (pi, pk) in peaks.iter().enumerate() {
                let cost = (pk.freq.ln() - pred_ln).abs();
                if cost <= gate {
                    pairs.push((cost, ti, pi));
                }
            }
        }
        pairs.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        let mut t_used = vec![false; active.len()];
        let mut p_used = vec![false; peaks.len()];
        for (_, ti, pi) in pairs {
            if t_used[ti] || p_used[pi] {
                continue;
            }
            t_used[ti] = true;
            p_used[pi] = true;
            let pk = &peaks[pi];
            let tr = &mut active[ti];
            let prev_ln = tr.freqs.last().unwrap().ln();
            tr.vel = 0.6 * tr.vel + 0.4 * (pk.freq.ln() - prev_ln) / dt;
            tr.frames.push(i);
            tr.times.push(t);
            tr.freqs.push(pk.freq);
            tr.bins.push(pk.bin);
            tr.phases.push(pk.phase);
            tr.raw_amps.push(pk.amp);
            tr.energy += pk.amp * pk.amp;
            tr.age = 0;
        }
        let mut keep = Vec::new();
        for (ti, mut tr) in active.into_iter().enumerate() {
            if t_used[ti] {
                keep.push(tr);
            } else {
                tr.age += 1;
                if tr.age > 2 {
                    done.push(tr);
                } else {
                    keep.push(tr);
                }
            }
        }
        active = keep;
        for (pi, pk) in peaks.iter().enumerate() {
            if !p_used[pi] {
                active.push(Track::new(i, t, pk));
            }
        }
    }
    done.extend(active);

    // 精化：逐点局部速度 + 峰区能量幅度。
    for tr in done.iter_mut() {
        let m = tr.times.len();
        tr.vels.resize(m, 0.0);
        tr.amps.resize(m, 0.0);
        for j in 0..m {
            let v = if m >= 3 && j > 0 && j < m - 1 {
                (tr.freqs[j + 1].ln() - tr.freqs[j - 1].ln()) / (tr.times[j + 1] - tr.times[j - 1])
            } else {
                tr.vel
            };
            tr.vels[j] = v;
            let fi = tr.frames[j];
            let row = &frame_mags[fi * bins..(fi + 1) * bins];
            tr.amps[j] = region_amp(row, tr.bins[j], tr.freqs[j], v, TR_N);
        }
        tr.energy = tr.amps.iter().map(|a| a * a).sum();
    }
    done.sort_by(|a, b| {
        b.energy
            .partial_cmp(&a.energy)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.times[0]
                    .partial_cmp(&b.times[0])
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                a.freqs[0]
                    .partial_cmp(&b.freqs[0])
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    (done, frame_mags, frames)
}

/// 由轨迹构造 Tone。
fn build_tone(tr: &Track, npts: usize, dur: f32, len: usize) -> Tone {
    let times = warped_times(npts, dur);
    let max_amp = tr.amps.iter().copied().fold(0.0f32, f32::max);
    let (slope, _) = log_slope(&tr.times, &tr.amps, 0.08 * max_amp);
    let decay = (-slope).clamp(0.0, 100.0);

    let t0 = tr.times[0];
    let tl = *tr.times.last().unwrap();
    let mut at = Vec::with_capacity(tr.times.len() + 2);
    let mut av = Vec::with_capacity(tr.amps.len() + 2);
    at.push((t0 - 0.02).max(0.0));
    av.push(0.0);
    at.extend_from_slice(&tr.times);
    av.extend_from_slice(&tr.amps);
    at.push(tl + 0.03);
    av.push(0.0);

    let mut freq = Vec::with_capacity(npts);
    let mut amp = Vec::with_capacity(npts);
    for &t in &times {
        freq.push(interp(&tr.times, &tr.freqs, t, true).clamp(FREQ_MIN, FREQ_MAX));
        let a = interp(&at, &av, t, false);
        let val = if a <= 1e-6 {
            0.0
        } else {
            ((a as f64) * ((decay * t) as f64).exp()).min(1.0) as f32
        };
        amp.push(val);
    }

    // 初相：取内部最强帧，修正中心窗 (-1)^k 与分数 bin，再减去频率积分。
    let half = (TR_N / 2) as f32 / SR;
    let mut best_j = 0usize;
    let mut best_a = -1.0f32;
    for j in 0..tr.times.len() {
        let tc = tr.times[j];
        if tc >= half && tc + half <= len as f32 / SR && tr.amps[j] > best_a {
            best_a = tr.amps[j];
            best_j = j;
        }
    }
    let f = tr.freqs[best_j];
    let k = tr.bins[best_j] as f32;
    let delta = f * TR_N as f32 / SR - k;
    let phase_tc = tr.phases[best_j] + std::f32::consts::FRAC_PI_2 + PI * (k + delta);
    // 积分 ∫0^tc f：起点前持 f0，轨迹内梯形。
    let mut integral = tr.freqs[0] * t0;
    for j in 1..=best_j {
        integral += 0.5 * (tr.freqs[j] + tr.freqs[j - 1]) * (tr.times[j] - tr.times[j - 1]);
    }
    let phase = wrap_phase(phase_tc - TAU * integral);
    Tone {
        times: vec![],
        freq,
        amp,
        decay,
        phase,
    }
}

fn noise_from_timeline(
    center: f32,
    bandwidth: f32,
    frame_times: &[f32],
    timeline: &[f32],
    times: &[f32],
) -> Noise {
    let max_r = timeline.iter().copied().fold(0.0f32, f32::max);
    let (slope, _) = log_slope(frame_times, timeline, 0.08 * max_r);
    let decay = (-slope).clamp(0.0, 100.0);
    let amp: Vec<f32> = times
        .iter()
        .map(|&t| {
            let r = interp(frame_times, timeline, t, false);
            if r <= 1e-6 {
                0.0
            } else {
                ((2.0 * r as f64) * ((decay * t) as f64).exp()).min(1.0) as f32
            }
        })
        .collect();
    Noise {
        texture: None,
        times: vec![],
        center,
        bandwidth,
        amp,
        decay,
    }
}

/// 幅度谱 masking 噪声估计：屏蔽轨迹峰区（含扫频展宽）后估计残差频带能量。
fn estimate_noise(
    frame_mags: &[f32],
    tracks: &[Track],
    max_noises: usize,
    npts: usize,
    dur: f32,
    cancel: &AtomicBool,
) -> Vec<Noise> {
    const FINE: usize = 24;
    let bins = TR_N / 2 + 1;
    let frames = frame_mags.len() / bins;
    if max_noises == 0 || frames == 0 {
        return Vec::new();
    }
    let mut edges = [0.0f32; FINE + 1];
    for (j, e) in edges.iter_mut().enumerate() {
        *e = 20.0 * (12000.0f32 / 20.0).powf(j as f32 / FINE as f32);
    }
    let mut bin_band = vec![0usize; bins];
    for (k, bb) in bin_band.iter_mut().enumerate() {
        let f = k as f32 * SR / TR_N as f32;
        let mut b = 0;
        while b < FINE - 1 && f >= edges[b + 1] {
            b += 1;
        }
        *bb = b;
    }
    let frame_times: Vec<f32> = (0..frames).map(|i| (i * TR_HOP) as f32 / SR).collect();

    let mut band_energy = [0.0f64; FINE];
    let mut frame_band = vec![0.0f32; frames * FINE];
    let mut rms_timeline = vec![0.0f32; frames];
    let mut avg_power = vec![0.0f64; bins];
    let mut noise_row = vec![0.0f32; bins];

    for i in 0..frames {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        noise_row.copy_from_slice(&frame_mags[i * bins..(i + 1) * bins]);
        let t = frame_times[i];
        // 屏蔽每条轨迹在本帧的峰区。
        for tr in tracks {
            let t0 = tr.times[0];
            let tl = *tr.times.last().unwrap();
            if t < t0 - 0.02 || t > tl + 0.02 {
                continue;
            }
            let f = interp(&tr.times, &tr.freqs, t, true);
            let v = interp(&tr.times, &tr.vels, t, false);
            let spread_hz = v.abs() * f * (TR_N as f32 / SR);
            let spread_bins = spread_hz / (SR / TR_N as f32);
            let w = (spread_bins * 0.5).ceil().max(3.0) as usize + 3;
            let cb = (f * TR_N as f32 / SR).round() as usize;
            let lo = cb.saturating_sub(w);
            let hi = (cb + w).min(bins - 1);
            noise_row[lo..=hi].fill(0.0);
        }
        let mut frame_rms_sq = 0.0f64;
        for k in 0..bins {
            let m = noise_row[k] as f64;
            let p = m * m * 0.5;
            avg_power[k] += m * m;
            band_energy[bin_band[k]] += p;
            frame_band[i * FINE + bin_band[k]] += p as f32;
            frame_rms_sq += p;
        }
        rms_timeline[i] = frame_rms_sq.sqrt() as f32;
    }

    let total: f64 = band_energy.iter().sum();
    if total < 1e-8 {
        return Vec::new();
    }

    // 平坦度判白噪声。
    let lo_bin = (100.0 * TR_N as f32 / SR) as usize;
    let hi_bin = ((11000.0 * TR_N as f32 / SR) as usize).min(bins - 1);
    let mut ln_sum = 0.0f64;
    let mut arith = 0.0f64;
    let mut cnt = 0usize;
    for &ap in &avg_power[lo_bin..=hi_bin] {
        let p = (ap / frames as f64).max(1e-12);
        ln_sum += p.ln();
        arith += p;
        cnt += 1;
    }
    let flatness = if cnt > 0 {
        (ln_sum / cnt as f64).exp() / (arith / cnt as f64)
    } else {
        0.0
    };
    let times = warped_times(npts, dur);
    if flatness > 0.55 {
        return vec![noise_from_timeline(
            0.0,
            12000.0,
            &frame_times,
            &rms_timeline,
            &times,
        )];
    }

    // 能量均衡连续分组。
    let mut groups: Vec<(usize, usize, f64)> = vec![(0, FINE, total)];
    while groups.len() < max_noises {
        let mut best: Option<usize> = None;
        for (gi, &(lo, hi, e)) in groups.iter().enumerate() {
            if hi - lo >= 2 && (best.is_none() || e > groups[best.unwrap()].2) {
                best = Some(gi);
            }
        }
        let gi = match best {
            Some(g) => g,
            None => break,
        };
        let (lo, hi, _) = groups[gi];
        let half = groups[gi].2 * 0.5;
        let mut acc = 0.0;
        let mut split = lo + 1;
        for (idx, &e) in band_energy[lo..hi - 1].iter().enumerate() {
            acc += e;
            split = lo + idx + 1;
            if acc >= half {
                break;
            }
        }
        let e1: f64 = band_energy[lo..split].iter().sum();
        let e2: f64 = band_energy[split..hi].iter().sum();
        groups.splice(gi..=gi, [(lo, split, e1), (split, hi, e2)]);
    }

    let mut noises = Vec::new();
    for (lo, hi, e) in groups {
        if e < total * 1e-3 && !noises.is_empty() {
            continue;
        }
        let lo_f = edges[lo];
        let hi_f = edges[hi];
        let center = (lo_f * hi_f).sqrt().clamp(FREQ_MIN, FREQ_MAX);
        let bw = (hi_f - lo_f).clamp(20.0, 12000.0);
        let timeline: Vec<f32> = (0..frames)
            .map(|i| {
                frame_band[i * FINE + lo..i * FINE + hi]
                    .iter()
                    .sum::<f32>()
                    .sqrt()
            })
            .collect();
        noises.push(noise_from_timeline(
            center,
            bw,
            &frame_times,
            &timeline,
            &times,
        ));
        if noises.len() >= max_noises {
            break;
        }
    }
    if noises.is_empty() {
        noises.push(noise_from_timeline(
            0.0,
            12000.0,
            &frame_times,
            &rms_timeline,
            &times,
        ));
    }
    noises
}

/// 生成候选初解：`[音调+屏蔽噪声, 纯噪声(全谱)]`，由 fit 按 loss 竞争。
///
/// 仅保留稳定（≥3 帧）轨迹作为音调；噪声 masking 只屏蔽这些真正保留的峰，
/// 避免未选中轨迹过度遮蔽低频（爆炸低频丢失）。纯噪声候选不屏蔽、保留原始频带
/// 能量，利于风 / 爆炸等非稳态输入。
pub fn initial_candidates(samples: &[f32], budget: Budget, cancel: &AtomicBool) -> Vec<Patch> {
    let (max_tones, max_noises, npts) = budget.limits();
    // fit 在分析前已检查时长，所有候选都使用完整输入。
    let count = samples.len() as u32;
    let dur = count as f32 / SR;
    let (tracks, frame_mags, _) = track_peaks(samples, cancel);

    let selected: Vec<Track> = tracks
        .iter()
        .filter(|tr| tr.times.len() >= 3 && tr.amps.iter().copied().fold(0.0f32, f32::max) >= 1e-3)
        .take(max_tones)
        .cloned()
        .collect();
    let tones: Vec<Tone> = selected
        .iter()
        .map(|tr| build_tone(tr, npts, dur, samples.len()))
        .collect();

    let noises_masked = estimate_noise(&frame_mags, &selected, max_noises, npts, dur, cancel);
    let tonal = Patch {
        transients: vec![],
        budget,
        seed: 0,
        samples: count,
        tones,
        noises: noises_masked,
    };

    let noises_full = estimate_noise(&frame_mags, &[], max_noises, npts, dur, cancel);
    let pure = Patch {
        transients: vec![],
        budget,
        seed: 0,
        samples: count,
        tones: Vec::new(),
        noises: noises_full,
    };

    vec![tonal, pure]
}

/// 生成音调初解 patch（未量化，测试便利）。
#[cfg(test)]
pub fn initial_patch(samples: &[f32], budget: Budget, cancel: &AtomicBool) -> Patch {
    initial_candidates(samples, budget, cancel).remove(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warped_times_shape() {
        let t = warped_times(4, 1.0);
        assert!((t[0] - 0.0).abs() < 1e-6);
        assert!((t[1] - 1.0 / 9.0).abs() < 1e-5);
        assert!((t[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn tracks_steady_tone() {
        let n = 12000;
        let x: Vec<f32> = (0..n)
            .map(|i| 0.7 * (TAU * 880.0 * i as f32 / SR).sin())
            .collect();
        let cancel = AtomicBool::new(false);
        let (tracks, _, _) = track_peaks(&x, &cancel);
        assert!(!tracks.is_empty());
        let top = &tracks[0];
        let f = top.freqs.iter().sum::<f32>() / top.freqs.len() as f32;
        assert!((f - 880.0).abs() < 15.0, "tracked {f}");
        // 稳态幅度补偿后接近 0.7。
        let a = top.amps.iter().sum::<f32>() / top.amps.len() as f32;
        assert!((a - 0.7).abs() < 0.15, "amp {a}");
    }

    #[test]
    fn tracks_fast_sweep() {
        let n = 8400;
        let dur = n as f32 / SR;
        let mut phase = 0.0f64;
        let mut x = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / SR;
            let f = 200.0 * (3500.0f32 / 200.0).powf(t / dur);
            x.push(0.7 * phase.sin() as f32);
            phase += TAU as f64 * f as f64 / SR as f64;
        }
        let cancel = AtomicBool::new(false);
        let (tracks, _, _) = track_peaks(&x, &cancel);
        let top = &tracks[0];
        assert!(
            top.times.len() > 15,
            "sweep track short: {}",
            top.times.len()
        );
        assert!(top.freqs[0] < 500.0, "start {}", top.freqs[0]);
        assert!(
            *top.freqs.last().unwrap() > 2500.0,
            "end {}",
            top.freqs.last().unwrap()
        );
        // 扫频幅度不应被严重低估。
        let a = top.amps.iter().sum::<f32>() / top.amps.len() as f32;
        assert!(a > 0.4, "sweep amp underestimated: {a}");
    }

    #[test]
    fn initial_patch_valid() {
        let n = 12000;
        let x: Vec<f32> = (0..n)
            .map(|i| 0.6 * (TAU * 660.0 * i as f32 / SR).sin())
            .collect();
        let cancel = AtomicBool::new(false);
        let p = initial_patch(&x, Budget::K1, &cancel);
        assert!(tinysfx_core::validate(&p).is_ok());
        assert!(!p.tones.is_empty());
        assert_eq!(tinysfx_core::synthesize(&p).len(), n);
    }

    #[test]
    fn pure_tone_minimal_noise() {
        // 纯音不应估计出强噪声（谱 masking 后残差极小）。
        let n = 12000;
        let x: Vec<f32> = (0..n)
            .map(|i| 0.7 * (TAU * 880.0 * i as f32 / SR).sin())
            .collect();
        let cancel = AtomicBool::new(false);
        let p = initial_patch(&x, Budget::K1, &cancel);
        let noise_energy: f32 = p
            .noises
            .iter()
            .map(|nz| nz.amp.iter().map(|a| a * a).sum::<f32>())
            .sum();
        assert!(noise_energy < 0.1, "spurious noise energy {noise_energy}");
    }
}
