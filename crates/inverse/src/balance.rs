//! Alternative residual models. Estimate the amplitudes jointly because
//! neighboring Butterworth passbands overlap considerably at their edges.
use crate::{
    SAMPLE_RATE,
    dsp::{Stft, frame_count},
};
use std::sync::atomic::{AtomicBool, Ordering};
use tinysfx_core::{Budget, Noise, Patch, Texture, encoded_len};

pub(super) struct Power {
    pub rows: Vec<Vec<f32>>,
    pub hz: f32,
    pub hop: usize,
    pub samples: usize,
}
impl Power {
    pub fn analyze(
        x: &[f32],
        window: usize,
        hop: usize,
        pad: usize,
        cancel: &AtomicBool,
    ) -> Option<Self> {
        let mut fft = Stft::padded(window, hop, pad);
        let mut rows = Vec::with_capacity(frame_count(x.len(), hop));
        for frame in 0..frame_count(x.len(), hop) {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mut row = vec![0.; fft.bins];
            fft.magnitudes(x, frame, &mut row);
            // Single-sided coherent amplitude -> mean-square power, Hann ENBW 1.5.
            for v in &mut row {
                *v = *v * *v / (3 * pad) as f32;
            }
            row[0] *= 2.;
            *row.last_mut().unwrap() *= 2.;
            rows.push(row);
        }
        Some(Self {
            rows,
            hz: SAMPLE_RATE as f32 / (window * pad) as f32,
            hop,
            samples: x.len(),
        })
    }
    fn mean(&self) -> Vec<f32> {
        let mut sum = vec![0.; self.rows[0].len()];
        for row in &self.rows {
            for (v, p) in sum.iter_mut().zip(row) {
                *v += p;
            }
        }
        for v in &mut sum {
            *v /= self.rows.len() as f32;
        }
        sum
    }
}

// Each row spans the audible range. Try alternative placements of the
// crossovers so quieter treble is not starved by loud low-frequency bins.
fn splits(b: Budget) -> &'static [&'static [f32]] {
    match b {
        Budget::B256 => &[&[500.], &[1350.], &[3200.]],
        Budget::K1 => &[
            &[600., 2000., 4800.],
            &[800., 2400., 5900.],
            &[450., 1500., 4000.],
            &[300., 950., 3200.],
        ],
        Budget::K4 => &[
            &[180., 460., 850., 1450., 2400., 3850., 5900.],
            &[300., 700., 1300., 2200., 3500., 5100., 7300.],
            &[120., 300., 620., 1100., 1900., 3200., 4900.],
        ],
    }
}
struct Band {
    bins: std::ops::Range<usize>,
    low: f32,
    high: f32,
}
fn bands(mean: &[f32], hz: f32, cuts: &[f32], tail: f32) -> Vec<Band> {
    let total = mean.iter().sum::<f32>();
    let mut result = vec![];
    let mut start = 0;
    for end in cuts
        .iter()
        .map(|c| (*c / hz).ceil() as usize)
        .chain([mean.len()])
    {
        let bins = start..end;
        start = end;
        let sum = mean[bins.clone()].iter().sum::<f32>();
        if sum <= (total * 1e-7).max(1e-14) {
            continue;
        }
        let quantile = |q: f32| {
            let mut power = 0.;
            for k in bins.clone() {
                let delta = sum * q - power;
                if delta <= mean[k] {
                    return (k as f32 - 1. + delta / mean[k].max(1e-20)).max(bins.start as f32)
                        * hz;
                }
                power += mean[k];
            }
            (bins.end - 1) as f32 * hz
        };
        let low = quantile(tail).clamp(20., 11800.);
        let high = (quantile(1. - 1.5 * tail) + 0.4 * hz).clamp(low + 65., 11900.);
        result.push(Band { bins, low, high });
    }
    result
}

// Match the playback cascade of sixth-order high- and low-pass filters.
// Normalize its power response, since the player normalizes filtered noise.
fn response(b: &Band, hz: f32, bins: usize) -> Vec<f32> {
    let warp = |f: f32| (std::f64::consts::PI * f as f64 / SAMPLE_RATE as f64).tan();
    let (lo, hi) = (warp(b.low), warp(b.high));
    let mut power: Vec<_> = (0..bins)
        .map(|k| {
            let w = warp((k as f32 * hz).clamp(1., 11999.));
            (1. / ((1. + (lo / w).powi(12)) * (1. + (w / hi).powi(12)))) as f32
        })
        .collect();
    let norm = power.iter().sum::<f32>().max(1e-15);
    for v in &mut power {
        *v /= norm;
    }
    power
}

fn dot(x: &[f32], y: &[f32]) -> f32 {
    x.iter().zip(y).map(|(a, b)| a * b).sum()
}

// Non-negative weighted least squares per frame. The tiny normal matrix
// and the projection onto the filters are shared by all frames.
fn unmix(grid: &Power, mean: &[f32], bands: &[Band]) -> Vec<Vec<f32>> {
    let floor = mean.iter().copied().fold(0., f32::max) * 4e-5 + 1e-16;
    let basis: Vec<_> = bands
        .iter()
        .map(|b| response(b, grid.hz, mean.len()))
        .collect();
    let weighted: Vec<Vec<f32>> = basis
        .iter()
        .map(|h| h.iter().zip(mean).map(|(v, p)| v / (p + floor)).collect())
        .collect();
    let gram: Vec<Vec<_>> = weighted
        .iter()
        .map(|w| basis.iter().map(|b| dot(b, w)).collect())
        .collect();
    let mut amp = vec![Vec::with_capacity(grid.rows.len()); bands.len()];
    let mut rhs = vec![0.; bands.len()];
    let mut gains = rhs.clone();
    for row in &grid.rows {
        for (a, w) in rhs.iter_mut().zip(&weighted) {
            *a = dot(w, row);
        }
        gains.fill(0.);
        for _ in 0..4 {
            for (i, g) in gram.iter().enumerate() {
                gains[i] = (gains[i] + (rhs[i] - dot(g, &gains)) / g[i].max(1e-16)).max(0.);
            }
        }
        for (a, g) in amp.iter_mut().zip(&gains) {
            a.push(2. * g.sqrt());
        }
    }
    amp
}

fn resample(x: &[f32], end: f32, n: usize, contrast: bool) -> Vec<f32> {
    let sigma = (0.33 * x.len() as f32 / n as f32).max(0.45);
    let radius = (3. * sigma).ceil() as isize;
    let peak = x.iter().copied().fold(1e-9, f32::max);
    (0..n)
        .map(|i| {
            let u = i as f32 * end / (n - 1) as f32;
            let center = u.round() as isize;
            let (mut sum, mut weight) = (0., 0.);
            for j in center - radius..=center + radius {
                let w = (-0.5 * ((j as f32 - u) / sigma).powi(2)).exp();
                sum += x[j.clamp(0, x.len() as isize - 1) as usize] * w;
                weight += w;
            }
            let mut v = sum / weight;
            if contrast {
                v *= (v / peak).sqrt().sqrt();
            }
            v.min(1.)
        })
        .collect()
}

fn with_noise(
    mut patch: Patch,
    grid: &Power,
    bands: &[Band],
    envelopes: &[Vec<f32>],
    detail: bool,
) -> Option<Patch> {
    if bands.is_empty() {
        return None;
    }
    patch.noises = bands
        .iter()
        .map(|b| Noise {
            center: (b.low + b.high) * 0.5,
            bandwidth: b.high - b.low,
            times: vec![],
            amp: vec![],
            decay: 0.,
            texture: Some(Texture {
                sharp: true,
                rate: 0.,
                depth: 0.,
                phase: 0.,
            }),
        })
        .collect();
    let available = patch.budget.bytes().checked_sub(encoded_len(&patch))?;
    // Every texture knot costs one byte. An alternative allocation assigns
    // more time resolution and dynamic range to scattered treble bursts.
    let extra = if detail { 0.85 } else { 0. };
    let share = available as f32 / (bands.len() as f32 + extra);
    for (i, (noise, env)) in patch.noises.iter_mut().zip(envelopes).enumerate() {
        let top = detail && i == bands.len() - 1;
        let n = (share * if top { 1. + extra } else { 1. }) as usize;
        if n < 2 {
            return None;
        }
        noise.amp = resample(
            env,
            grid.samples as f32 / grid.hop as f32,
            n.min(512).min(env.len() + 1),
            top,
        );
        let duration = grid.samples as f32 / SAMPLE_RATE as f32;
        noise.texture = Some(crate::texture::modulation(&mut noise.amp, duration));
    }
    Some(patch)
}

pub(super) fn residual(p: Patch, grid: &Power) -> Option<Patch> {
    let cuts: &[f32] = match p.budget {
        Budget::B256 => &[1200.],
        Budget::K1 => &[420., 1350., 3650.],
        Budget::K4 => splits(Budget::K4)[0],
    };
    let bands = bands(&grid.mean(), grid.hz, cuts, 0.014);
    let amp: Vec<Vec<_>> = bands
        .iter()
        .map(|b| {
            grid.rows
                .iter()
                .map(|row| 2. * row[b.bins.clone()].iter().sum::<f32>().sqrt())
                .collect()
        })
        .collect();
    with_noise(p, grid, &bands, &amp, false)
}

pub(super) fn candidates(x: &[f32], source: &Patch, cancel: &AtomicBool) -> Vec<Patch> {
    let Some(mut grid) = Power::analyze(x, 512, 48, 1, cancel) else {
        return vec![];
    };
    let mut p = source.clone();
    p.noises.clear();
    p.transients.clear();
    // Keep stationary narrow carriers and inpaint their main lobes before
    // estimating the noise bed. Moving harmonics get their own residual.
    p.tones.retain(|t| {
        let min = t.freq.iter().copied().fold(f32::INFINITY, f32::min);
        t.freq.iter().all(|v| *v < 1.05 * min) && t.amp.iter().any(|v| *v > 0.)
    });
    for t in &p.tones {
        let f = t.freq.iter().sum::<f32>() / t.freq.len() as f32;
        let l = ((f - 90.) / grid.hz).ceil() as usize;
        let h = ((f + 90.) / grid.hz).ceil() as usize;
        if l == 0 || h >= grid.rows[0].len() {
            continue;
        }
        for row in &mut grid.rows {
            let background = (row[l - 1] + row[h]) * 0.5;
            for value in &mut row[l..h] {
                *value = value.min(background);
            }
        }
    }
    let mean = grid.mean();
    let mut out = Vec::new();
    for cuts in splits(p.budget) {
        for tail in [0.02, 0.05] {
            if cancel.load(Ordering::Relaxed) {
                return out;
            }
            let bands = bands(&mean, grid.hz, cuts, tail);
            if bands.is_empty() {
                continue;
            }
            let amp = unmix(&grid, &mean, &bands);
            for detail in [false, true] {
                if let Some(trial) = with_noise(p.clone(), &grid, &bands, &amp, detail) {
                    out.push(trial);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinysfx_core::{encode, synthesize};

    #[test]
    fn fit_quiet_high_band_beside_loud_bass() {
        let mut state = 13u32;
        let x: Vec<_> = (0..12000)
            .map(|i| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = state as f32 / u32::MAX as f32 - 0.5;
                let t = std::f32::consts::TAU * i as f32 / 24000.;
                0.28 * (177. * t).sin() + 0.04 * (6430. * t).sin() + 0.002 * noise
            })
            .collect();
        for budget in [Budget::B256, Budget::K1, Budget::K4] {
            let mut p = Patch {
                budget,
                seed: 0,
                samples: x.len() as u32,
                tones: vec![],
                noises: vec![],
                transients: vec![],
            };
            let models = candidates(&x, &p, &AtomicBool::new(false));
            assert!(!models.is_empty());
            assert!(models.iter().any(|m| {
                m.noises
                    .iter()
                    .any(|a| a.center > 5000. && a.amp.iter().any(|v| *v > 0.01))
            }));
            for m in models {
                assert!(encode(&m).unwrap().len() <= budget.bytes());
                assert!(synthesize(&m).iter().all(|v| v.is_finite()));
            }
            p.samples = 2400;
            assert!(candidates(&[0.; 2400], &p, &AtomicBool::new(false)).is_empty());
        }
    }
}
