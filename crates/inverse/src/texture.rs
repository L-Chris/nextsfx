//! Independent long-window, residual and attack analysis. No sample labels
//! enter this module. Models compete with the short-window ridge tracker.
use crate::dsp::{Stft, frame_count, hann};
use rustfft::{FftPlanner, num_complex::Complex};
use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicBool, Ordering},
};
use tinysfx_core::{Budget, Noise, Patch, SAMPLE_RATE, Texture, Tone, Transient};
const SR: f32 = SAMPLE_RATE as f32;
const N: usize = 1024;
const HOP: usize = 120;
const BINS: usize = N / 2 + 1;
const HZ: f32 = SR / N as f32;

/// Estimate fixed carriers over the clip. Local peak contrast prevents
/// broadband energy from consuming the oscillator budget.
fn carriers(x: &[f32], limit: usize) -> (Vec<Tone>, Vec<f32>) {
    let n = x.len().next_power_of_two();
    let mut z = vec![Complex::default(); n];
    for ((c, s), w) in z.iter_mut().zip(x).zip(hann(x.len())) {
        c.re = s * w;
    }
    FftPlanner::new().plan_fft_forward(n).process(&mut z);
    let ps: Vec<f32> = z[..n / 2].iter().map(|c| c.norm_sqr()).collect();
    let min = ps.iter().sum::<f32>() * 0.0004;
    let mut peaks = Vec::new();
    for k in 3..ps.len() - 3 {
        if ps[k] <= min || ps[k] <= ps[k - 1] || ps[k] < ps[k + 1] {
            continue;
        }
        let local = &ps[k.saturating_sub(50)..(k + 51).min(ps.len())];
        let mut window = local.to_vec();
        let mid = window.len() / 2;
        if ps[k] < 26. * *window.select_nth_unstable_by(mid, f32::total_cmp).1 {
            continue;
        }
        let [a, b, c] = [k - 1, k, k + 1].map(|j| ps[j].max(1e-20).ln());
        let d = (0.5 * (a - c) / (a - 2. * b + c)).clamp(-0.5, 0.5);
        let f = (k as f32 + d) * SR / n as f32;
        if (20.0..=11900.).contains(&f) {
            peaks.push((ps[k], f))
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut residual = x.to_vec();
    let mut tones = vec![];
    for (_, f) in peaks.into_iter().take(limit) {
        let step = Complex::<f64>::from_polar(1., std::f64::consts::TAU * f as f64 / SR as f64);
        let mut ph = Complex::new(1., 0.);
        let mut s = Complex::<f64>::default();
        for &v in &residual {
            s += ph * (v as f64);
            ph *= step;
        }
        s *= 2. / x.len() as f64;
        let amp = (s.norm() as f32).min(1.);
        let phase = (s.re.atan2(s.im) as f32).rem_euclid(TAU);
        ph = Complex::new(1., 0.);
        for v in &mut residual {
            *v -= (ph.re * s.re + ph.im * s.im) as f32;
            ph *= step;
        }
        tones.push(Tone {
            freq: vec![f; 2],
            amp: vec![amp; 2],
            phase,
            decay: 0.,
            times: vec![],
        });
    }
    (tones, residual)
}

// A stationary carrier with exponential decay is often a better description
// than interpolating the spurious bends at the zero-padded window boundaries.
fn decay_candidate(x: &[f32], tones: &[Tone], budget: Budget) -> Patch {
    let mut out = Patch {
        budget,
        seed: 0,
        samples: x.len() as u32,
        tones: vec![],
        noises: vec![],
        transients: vec![],
    };
    for tone in tones {
        let freq = tone.freq[0];
        let size = ((SR * 6. / freq) as usize).clamp(384, 1200);
        let mut times = vec![];
        let mut amps = vec![];
        let step = Complex::from_polar(1., std::f64::consts::TAU * freq as f64 / SR as f64);
        let mut phase = Complex::new(1., 0.);
        for (i, chunk) in x.chunks_exact(size).enumerate() {
            let mut z = Complex::<f64>::default();
            for &v in chunk {
                z += phase * v as f64;
                phase *= step;
            }
            amps.push((2. * z.norm() / size as f64) as f32);
            times.push((i as f32 + 0.5) * size as f32 / SR);
        }
        let peak = amps.iter().copied().fold(0., f32::max);
        let (slope, count) = crate::dsp::log_slope(&times, &amps, peak * 0.05);
        if count < 2 {
            continue;
        }
        let decay = (-slope).clamp(0., 100.);
        // Weighted projection onto the decaying complex carrier.
        let fade = (-decay as f64 / SR as f64).exp();
        let mut z = Complex::<f64>::default();
        let mut energy = 0.;
        let mut ph = Complex::<f64>::new(1., 0.);
        for &v in x {
            z += ph * v as f64;
            energy += ph.norm_sqr();
            ph *= step * fade;
        }
        let mut layer = tone.clone();
        layer.amp.fill((2. * z.norm() / energy).min(1.) as f32);
        layer.phase = (z.re.atan2(z.im) as f32).rem_euclid(TAU);
        layer.decay = decay;
        out.tones.push(layer);
    }
    out
}

// Onsets are localized to 2 ms blocks. Use a separate window to determine
// the burst bandwidth and follow its energy until one e-fold of decay.
fn attacks(x: &[f32], count: usize) -> Vec<Transient> {
    let rms: Vec<_> = x
        .chunks(48)
        .map(|a| (a.iter().map(|s| s * s).sum::<f32>() / a.len() as f32).sqrt())
        .collect();
    let peak = rms.iter().copied().fold(0., f32::max);
    let mut events = Vec::new();
    for i in 0..rms.len() - 2 {
        let back = &rms[i.saturating_sub(8)..i];
        let floor = back.iter().copied().fold(0., f32::max);
        let top = (i..(i + 6).min(rms.len()))
            .max_by(|&a, &b| rms[a].total_cmp(&rms[b]))
            .unwrap();
        let v = rms[top];
        if v < peak * 0.08 || rms[i] < floor * 1.7 + 0.0002 || v < floor * 2.4 {
            continue;
        }
        let end = (top + 1..rms.len().min(top + 125)).find(|&k| rms[k] <= v * 0.37);
        if let Some(end) = end {
            events.push((v - floor, i, top, end));
        }
    }
    events.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut st = Stft::new(256, 48);
    let mut mags = vec![0.; 129];
    let mut hits: Vec<Transient> = vec![];
    for (gain, i, top, end) in events {
        let start = (i * 48) as f32 / x.len() as f32;
        if hits
            .iter()
            .any(|t| (t.start - start).abs() * (x.len() as f32) < SR * 0.018)
        {
            continue;
        }
        st.magnitudes(x, top, &mut mags);
        let e = mags.iter().map(|v| v * v).sum::<f32>().max(1e-12);
        let center = mags
            .iter()
            .enumerate()
            .map(|(k, v)| k as f32 * SR / 256. * v * v)
            .sum::<f32>()
            / e;
        let width = 3.
            * (mags
                .iter()
                .enumerate()
                .map(|(k, v)| (k as f32 * SR / 256. - center).powi(2) * v * v)
                .sum::<f32>()
                / e)
                .sqrt();
        hits.push(Transient {
            start,
            attack_ms: ((top - i) * 2) as f32,
            release_ms: ((end - top) * 2) as f32,
            gain: (1.7 * gain).min(1.),
            center: center.clamp(20., 11900.),
            bandwidth: width.clamp(90., 12000.),
        });
        if hits.len() >= count {
            break;
        }
    }
    hits
}

/// Quantiles avoid assigning the empty gap between clusters to a noise layer.
fn bands(power: &[f32], count: usize) -> Vec<(usize, usize, f32, f32)> {
    let max = power.iter().copied().fold(0., f32::max);
    if max < 1e-12 {
        return vec![];
    }
    let weights: Vec<_> = power
        .iter()
        .enumerate()
        .map(|(k, &e)| {
            if k == 0 || e < max * 0.0003 {
                0.
            } else {
                e.powf(0.68)
            }
        })
        .collect();
    let total = weights.iter().sum::<f32>();
    let mut centers = vec![];
    let mut cum = 0.;
    for (k, w) in weights.iter().enumerate() {
        cum += w;
        while centers.len() < count && cum > total * (centers.len() as f32 + 0.5) / count as f32 {
            centers.push((k as f32).ln())
        }
    }
    if centers.is_empty() {
        return vec![];
    }
    let mut bounds = vec![1; centers.len() + 1];
    *bounds.last_mut().unwrap() = power.len();
    for _ in 0..12 {
        for (j, w) in centers.windows(2).enumerate() {
            bounds[j + 1] = ((0.5 * (w[0] + w[1])).exp().ceil() as usize).clamp(1, power.len());
        }
        for (ix, band) in bounds.windows(2).enumerate() {
            let range = band[0]..band[1];
            let s = weights[range.clone()].iter().sum::<f32>();
            if s > 0. {
                centers[ix] = range.map(|k| (k as f32).ln() * weights[k]).sum::<f32>() / s;
            }
        }
    }
    let sum = power.iter().sum::<f32>();
    let mut result = vec![];
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let energy = power[a..b].iter().sum::<f32>();
        if energy <= sum * 0.00001 {
            continue;
        }
        let percentile = |p: f32| {
            let mut acc = 0.;
            for (k, &value) in power.iter().enumerate().take(b).skip(a) {
                acc += value;
                if acc >= energy * p {
                    return k as f32 * HZ;
                }
            }
            b as f32 * HZ
        };
        let (lo, hi) = (percentile(0.04), percentile(0.96));
        result.push((
            a,
            b,
            ((lo + hi) * 0.5).clamp(20., 11900.),
            ((hi - lo) * 1.09).clamp(2. * HZ, 12000.),
        ));
    }
    result
}

// Factor coherent tremolo out of the band envelope, leaving its irregular
// motion for the adaptive knots. Require three cycles and significant power.
pub(super) fn modulation(a: &mut [f32], duration: f32) -> Texture {
    let mut t = Texture {
        rate: 0.,
        depth: 0.,
        phase: 0.,
        sharp: true,
    };
    let mean = a.iter().sum::<f32>() / a.len() as f32;
    let var = a.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / a.len() as f32;
    if mean < 1e-5 || var < (0.05 * mean).powi(2) {
        return t;
    }
    let mut best = 0.;
    for k in 3..=(duration * 48.) as usize {
        let delta = Complex::from_polar(1., TAU * k as f32 / a.len() as f32);
        let mut ph = Complex::new(1., 0.);
        let mut z = Complex::<f32>::default();
        for &v in a.iter() {
            z += ph * (v - mean);
            ph *= delta;
        }
        z *= 2. / a.len() as f32;
        let amp = z.norm();
        if amp > best && amp * amp > 0.6 * var {
            best = amp;
            t.rate = k as f32 / duration;
            t.phase = z.re.atan2(z.im).rem_euclid(TAU);
            t.depth = (amp / mean).min(0.85);
        }
    }
    let size = a.len();
    for (i, v) in a.iter_mut().enumerate() {
        let phase = TAU * t.rate * i as f32 * duration / (size - 1) as f32 + t.phase;
        *v = (*v / (1. + t.depth * phase.sin())).clamp(0., 1.);
    }
    t
}

fn texture(x: &[f32], count: usize, cancel: &AtomicBool) -> Vec<Noise> {
    let mut st = Stft::new(N, HOP);
    let mut power = vec![0.; BINS];
    let mut frames = vec![0.; BINS * frame_count(x.len(), HOP)];
    for (i, frame) in frames.as_chunks_mut::<BINS>().0.iter_mut().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        st.magnitudes(x, i, frame);
        for (v, p) in frame.iter_mut().zip(&mut power) {
            *v = *v * *v / 3.;
            *p += *v;
        }
    }
    let duration = x.len() as f32 / SR;
    let mut out = vec![];
    for (lo, hi, center, bandwidth) in bands(&power, count) {
        let energy: Vec<f32> = frames
            .as_chunks::<BINS>()
            .0
            .iter()
            .map(|fr| fr[lo..hi].iter().sum())
            .collect();
        let h = (1200. / bandwidth).round().clamp(1., 8.) as usize;
        let points = energy.len().div_ceil(2) + 1;
        let mut amp = Vec::with_capacity(points);
        for i in 0..points {
            let j = i * (energy.len() - 1) / (points - 1);
            let a = &energy[j.saturating_sub(h)..(j + h + 1).min(energy.len())];
            amp.push((2. * (a.iter().sum::<f32>() / a.len() as f32).sqrt()).min(1.));
        }
        let texture = Some(modulation(&mut amp, duration));
        out.push(Noise {
            center,
            bandwidth,
            amp,
            decay: 0.,
            texture,
            times: vec![],
        });
    }
    out
}

/// Construct independent candidates from the input, never from a sample id.
pub fn candidates(x: &[f32], budget: Budget, tracked: &Patch, cancel: &AtomicBool) -> Vec<Patch> {
    let (nt, nb, _) = budget.limits();
    let (tones, residual) = carriers(x, nt);
    let hits = attacks(&residual, (budget.bytes() / 64).min(32));
    let mut out = Vec::new();
    let mut add = |p: &Patch| out.extend(crate::allocate::allocate(p));
    if !tones.is_empty() {
        add(&decay_candidate(x, &tones, budget));
    }
    let mut mixed = tracked.clone();
    mixed.transients = hits.clone();
    add(&mixed);
    if !hits.is_empty() {
        let mut attack = mixed.clone();
        attack.noises.clear();
        add(&attack);
    }
    if cancel.load(Ordering::Relaxed) {
        return out;
    }
    let noises = texture(&residual, nb, cancel);
    let mut bed = Patch {
        tones,
        noises,
        seed: 5,
        budget,
        samples: x.len() as u32,
        transients: vec![],
    };
    add(&bed);
    if !hits.is_empty() {
        let mut burst = bed.clone();
        for t in &hits {
            for noise in &mut burst.noises {
                let n = noise.amp.len();
                for (i, v) in noise.amp.iter_mut().enumerate() {
                    let dt = (i as f32 / (n - 1) as f32 - t.start) * x.len() as f32 / SR * 1000.;
                    if dt >= -5. && dt < t.attack_ms + 3. * t.release_ms {
                        *v *= 1. - 0.8 * (-(dt - t.attack_ms).max(0.) / t.release_ms).exp();
                    }
                }
            }
        }
        burst.transients = hits;
        add(&burst);
    }
    for n in &mut bed.noises {
        n.texture.as_mut().unwrap().sharp = false
    }
    add(&bed);
    out
}
